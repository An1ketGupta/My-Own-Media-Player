use super::{EngineError, EngineInfo, VideoSurface, ffi::playback::Backend, verify_runtime};
use crate::{
    adjust::{self, Chapter, Decoded, LoopPoints, Picture, SubtitleStyle, Visual},
    artwork::{self, ArtQuery},
    controller::{Generation, Phase, PlaybackEvent, PlaybackState},
    effects::{self, FileSound, SoundSettings},
    found_subtitles,
    i18n::tr,
    interaction::TransportSettings,
    resume::{self, Stored},
    tr,
    tracks::{self, SubtitleMode, Track, TrackInfo, TrackKind, TrackPreferences},
};
use std::ffi::CString;
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Debug)]
pub enum EngineStatus {
    Initializing,
    Ready(EngineInfo),
    Surface(Arc<VideoSurface>),
    Unavailable(EngineError),
    Failure(String),
    /// Informational message that does not indicate a failure.
    Notice(String),
    Stopped,
}
#[derive(Clone, Debug, Default)]
pub struct PlaybackSnapshot {
    pub state: PlaybackState,
    /// The file has a real video; cover art and visuals do not count.
    pub has_video: bool,
    /// What the picture area shows for a file without video.
    pub backdrop: Backdrop,
    /// What to search for when the current audio file has no cover anywhere on this computer.
    pub missing_art: Option<ArtQuery>,
    /// Where pictures found online are kept.
    pub art_folder: Option<PathBuf>,
    /// Where subtitles found online are kept.
    pub subtitle_folder: Option<PathBuf>,
    pub decoder: String,
    pub audio_output: String,
    pub error: Option<String>,
    pub loads: u64,
    pub transport: TransportSettings,
    pub confirmed_transport: TransportSettings,
    pub title: String,
    pub artist: String,
    /// Confirmed tracks of the active generation, in engine order.
    pub tracks: Vec<Track>,
    /// Confirmed subtitle delay in seconds; positive displays subtitles later.
    pub subtitle_delay: f64,
    /// Session language/subtitle preferences captured before each load.
    pub preferences: TrackPreferences,
    /// Saved position (seconds) applied to the current generation before it unpaused.
    pub resumed: Option<(Generation, f64)>,
    /// Per-file engine counters for video: frames dropped at output, frames dropped by the
    /// decoder, and frames shown late. `None` until sampled (or without video).
    pub frame_counters: Option<FrameCounters>,
    /// Engine-reported audio/video difference in seconds (`avsync`). Diagnostic only: it is the
    /// engine's own estimate, not an observed on-screen/loudspeaker offset.
    pub av_offset: Option<f64>,
    /// Engine description of the active video codec, for verification records.
    pub video_codec: String,
    pub chapters: Vec<Chapter>,
    /// Confirmed audio delay in seconds; positive plays sound later.
    pub audio_delay: f64,
    pub loop_points: LoopPoints,
    /// Requested picture adjustments of the current item.
    pub picture: Picture,
    /// The engine's own aspect, crop and zoom values, for verification records.
    pub engine_picture: [String; 3],
    /// Saved look of text subtitles, applied to every file.
    pub subtitle_style: SubtitleStyle,
    /// Chosen output device; `auto` follows the Windows default.
    pub audio_device: String,
    pub audio_devices: Vec<AudioDevice>,
    /// Saved visual for files without video.
    pub visual: Visual,
    pub information: Option<(Generation, Vec<InfoSection>)>,
    /// Saved sound effects, applied to every file.
    pub sound: SoundSettings,
    /// Requested stereo mode and pitch of the current item.
    pub file_sound: FileSound,
    /// The device turned passthrough down, so sound is decoded here.
    pub passthrough_refused: bool,
    /// Values read back from the engine with `information`, for verification records.
    pub engine_values: Vec<(&'static str, String)>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Backdrop {
    #[default]
    None,
    Artwork,
    Visual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioDevice {
    pub name: String,
    pub description: String,
}
/// One group of the media information panel: a heading and its (label, value) rows.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoSection {
    pub heading: String,
    pub rows: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameCounters {
    pub dropped: u64,
    pub decoder_dropped: u64,
    pub delayed: u64,
}

/// One media open. `start` is a saved point whose file identity the caller already verified;
/// it is applied only after FILE_LOADED confirms a seekable video of sufficient duration.
#[derive(Clone, Debug, Default)]
pub struct OpenRequest {
    pub path: PathBuf,
    pub software: bool,
    pub subtitles: Vec<PathBuf>,
    pub start: Option<Stored>,
    /// Keep the item paused after loading (e.g. replacing a paused active queue entry).
    pub paused: bool,
}
enum Command {
    Open {
        generation: Generation,
        path: PathBuf,
        software: bool,
        subtitles: Vec<PathBuf>,
        start: Option<Stored>,
        paused: bool,
    },
    Pause(Generation, bool),
    Seek(Generation, f64),
    Settings(TransportSettings),
    Track(Generation, TrackKind, Option<i64>),
    AddSubtitle(Generation, PathBuf),
    SubtitleDelay(Generation, f64),
    /// Vertical subtitle position in percent of the picture height (100 = bottom).
    SubtitlePosition(u8),
    Picture(Generation, Picture),
    AudioDelay(Generation, f64),
    Loop(Generation, LoopPoints),
    /// Show the next (`true`) or previous frame and stay paused.
    Step(Generation, bool),
    /// Save the picture as a PNG in this directory, named after the media and position.
    Snapshot(Generation, PathBuf),
    /// Apply the sound effects stored in the snapshot.
    Sound,
    /// Apply the style or device stored in the snapshot.
    SubtitleStyle,
    AudioDevice,
    /// Show the visual stored in the snapshot.
    Visual,
    /// Show this picture as the cover of the current audio file.
    Artwork(Generation, PathBuf),
    RefreshDevices,
    Information(Generation),
}
struct Action {
    generation: Generation,
    args: Vec<String>,
    load: bool,
    fatal: bool,
    /// Product message for a rejected command; otherwise a generic code is reported.
    message: Option<&'static str>,
    /// Re-read the track list after the engine replies.
    tracks: bool,
    /// Message shown once the engine accepts the command.
    done: Option<String>,
}
impl Action {
    fn new(generation: Generation, args: &[&str]) -> Self {
        Self {
            generation,
            args: args.iter().map(|value| (*value).to_owned()).collect(),
            load: false,
            fatal: false,
            message: None,
            tracks: false,
            done: None,
        }
    }
    fn tracks(mut self, message: &'static str) -> Self {
        self.tracks = true;
        self.message = Some(message);
        self
    }
}
const SUBTITLE_FAILED: &str = "This subtitle file could not be loaded. Check that it is a readable SRT, ASS/SSA or WebVTT file.";
const PLAYBACK_FAILED: &str = "This file could not be played. Open another file or retry.";
const SNAPSHOT_FAILED: &str =
    "The snapshot could not be saved. Check that your Pictures folder is writable.";
const PASSTHROUGH_REFUSED: &str =
    "The sound device does not accept surround passthrough. Playing decoded sound instead.";
const DEVICE_LOST: &str = "The chosen sound device is unavailable. Using the default device.";
/// Properties that return to these values for each file, or follow saved settings.
const PROPERTY_DEFAULTS: &[(&str, &str)] = &[
    ("video-aspect-override", "no"),
    ("video-crop", ""),
    ("video-zoom", "0"),
    ("vf", ""),
    ("video-rotate", "0"),
    ("brightness", "0"),
    ("contrast", "0"),
    ("saturation", "0"),
    ("hue", "0"),
    ("gamma", "0"),
    ("sharpen", "0"),
    ("deband", "no"),
    ("deinterlace", "auto"),
    ("audio-spdif", ""),
    ("af", ""),
    ("pitch", "1.000000"),
    ("ab-loop-a", "no"),
    ("ab-loop-b", "no"),
    ("audio-delay", "0"),
    ("sub-scale", "1"),
    ("sub-font", "sans-serif"),
    ("sub-color", "#FFFFFFFF"),
    ("sub-codepage", "auto"),
    ("audio-device", "auto"),
    // The same as at startup: only Windows' own output.
    (OUTPUT, DEVICE_OUTPUT),
    (GRAPH, ""),
];
/// Filter graph that draws visuals. While it is set, the engine ignores `aid`.
const GRAPH: &str = "lavfi-complex";
/// How videos larger than `SIMPLE` are scaled, with the engine's own values for all others. In a
/// window smaller than the video, fine patterns get slightly rougher. It takes a tenth of the work on
/// the graphics chip and less memory. Unlike `gpu-dumb-mode`, this leaves sharpening and debanding
/// working.
const SCALING: [(&std::ffi::CStr, &std::ffi::CStr, &std::ffi::CStr); 6] = [
    (c"scale", c"bilinear", c"lanczos"),
    (c"dscale", c"bilinear", c"hermite"),
    (c"correct-downscaling", c"no", c"yes"),
    (c"linear-downscaling", c"no", c"yes"),
    (c"sigmoid-upscaling", c"no", c"yes"),
    (c"dither", c"no", c"fruit"),
];
/// Pixels of a 720p video. Anything larger usually fills more pixels than the window has.
const SIMPLE: f64 = 1280.0 * 720.0;
/// Draw a decoded frame where the decoder left it, with the engine's own values when it is copied
/// first. The copy takes as much of the graphics chip as all other drawing. But a decoder adds rows
/// and columns, such as 1088 rows for 1080, and without the copy the engine would squeeze them into
/// the picture. The second setting tells it about them.
const COPYLESS: [(&std::ffi::CStr, &std::ffi::CStr, &std::ffi::CStr); 2] = [
    (c"d3d11va-zero-copy", c"yes", c"no"),
    (CROPPING, c"apply_cropping=0", c""),
];
const CROPPING: &std::ffi::CStr = c"vd-lavc-o";
/// Size of the video in a file, without what the decoder adds.
fn decoded_size(engine: &Backend) -> Option<(u32, u32)> {
    let size = |crop, whole| {
        engine
            .number(crop)
            .or_else(|| engine.number(whole))
            .map(|size| size as u32)
    };
    Some((
        size(c"video-dec-params/crop-w", c"video-dec-params/w")?,
        size(c"video-dec-params/crop-h", c"video-dec-params/h")?,
    ))
}
/// Prepare the engine for the file it opened, before a decoder starts and the first picture is drawn.
/// Returns whether its drawing starts again. `copyless` is what that drawing was started with.
fn prepare(engine: &Backend, copyless: &mut bool) -> bool {
    let videos: Vec<_> = read_tracks(engine)
        .into_iter()
        .filter(|track| track.kind == TrackKind::Video && !track.info.artwork)
        .collect();
    if videos.is_empty() {
        return false;
    }
    let set = |settings: &[(&std::ffi::CStr, &std::ffi::CStr, &std::ffi::CStr)], first: bool| {
        for (name, yes, no) in settings {
            engine.set_now(name, if first { yes } else { no });
        }
    };
    set(&SCALING, large_video(engine));
    let direct = shown_without_copy(&videos);
    set(&COPYLESS, direct);
    std::mem::replace(copyless, direct) != direct && engine.surface.restart()
}
/// Whether the opened file has a video larger than `SIMPLE`. Asked before a track is chosen.
fn large_video(engine: &Backend) -> bool {
    let count = engine
        .number(c"track-list/count")
        .map_or(0, |count| (count.max(0.0) as usize).min(tracks::MAX_TRACKS));
    let property = |index: usize, name: &str| {
        CString::new(format!("track-list/{index}/{name}")).expect("ASCII property name")
    };
    (0..count).any(|index| {
        // Cover pictures can be large too, and are drawn only once.
        !engine.flag(&property(index, "albumart"))
            && engine
                .number(&property(index, "demux-w"))
                .zip(engine.number(&property(index, "demux-h")))
                .is_some_and(|(width, height)| width * height > SIMPLE)
    })
}
/// Whether `COPYLESS` is right for a file with these videos. Only H.264 states all that its decoder adds.
fn shown_without_copy(videos: &[Track]) -> bool {
    videos
        .iter()
        .all(|track| track.info.codec.as_deref() == Some("h264"))
}
/// Longest wait for the window's thread to start the engine's drawing again.
const RESTART_WAIT: Duration = Duration::from_secs(2);
const OUTPUT: &str = "ao";
const DEVICE_OUTPUT: &str = "wasapi";
/// Accepts sound at once and plays none. It stands in while the first picture is prepared.
const NO_OUTPUT: &str = "null";
/// Starting the sound device takes about a third of a second, and the engine shows no picture
/// before its sound output is ready. A file is therefore opened with a stand-in output. The device
/// starts when the picture is up, and playback begins once the device is ready.
#[derive(Clone, Copy)]
struct LateSound {
    generation: Generation,
    /// Playback is meant to run; it only waits for the device.
    play: bool,
    stage: Stage,
    since: Instant,
}
#[derive(Clone, Copy)]
enum Stage {
    Loading,
    /// Waiting for the first picture, which has been shown when true.
    Picture(bool),
    Device,
    Starting,
}
/// A picture or a device that takes longer no longer holds playback back.
const PICTURE_WAIT: Duration = Duration::from_secs(1);
const DEVICE_WAIT: Duration = Duration::from_secs(3);
const ARTWORK_FAILED: &str = "The cover picture could not be shown.";
const VISUAL_FAILED: &str = "The visuals could not be shown for this file.";
const TRACK_FAILED: &str = "That track could not be selected. Choose another track.";
const SNAPSHOT: &str = "screenshot-to-file";
/// One snapshot was written or given up.
/// Lock state that the engine thread holds only for moments. Gives up after a few milliseconds, so
/// that painting never stands still.
fn briefly<T>(state: &Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
    for _ in 0..5 {
        match state.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::Poisoned(_)) => return None,
            Err(std::sync::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(1)),
        }
    }
    None
}
fn settle(snapshots: &AtomicUsize) {
    let _ = snapshots.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
}
struct Queue {
    items: VecDeque<Command>,
}
pub struct EngineWorker {
    commands: Arc<Mutex<Queue>>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
    events: Option<Receiver<EngineStatus>>,
    shutdown: Arc<AtomicBool>,
    stop_playback: Arc<AtomicBool>,
    retry: Arc<AtomicBool>,
    /// Snapshots asked for and not yet written. The engine writes them itself.
    snapshots: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}
impl EngineWorker {
    pub fn start(
        directory: PathBuf,
        shaders: Option<PathBuf>,
        repaint: impl Fn() + Send + Sync + 'static,
        frame: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, EngineError> {
        let commands = Arc::new(Mutex::new(Queue {
            items: VecDeque::new(),
        }));
        let snapshot = Arc::new(Mutex::new(PlaybackSnapshot::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop_playback = Arc::new(AtomicBool::new(false));
        let retry = Arc::new(AtomicBool::new(true));
        let snapshots = Arc::new(AtomicUsize::new(0));
        let (sender, events) = mpsc::sync_channel(128);
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
        let frame: Arc<dyn Fn() + Send + Sync> = Arc::new(frame);
        let queue = commands.clone();
        let view = snapshot.clone();
        let closing = shutdown.clone();
        let stop = stop_playback.clone();
        let again = retry.clone();
        let writing = snapshots.clone();
        let run = move || {
            let publish = |status| {
                let ok = sender.send(status).is_ok();
                notify();
                ok
            };
            let mut backend: Option<Backend> = None;
            let mut actions = VecDeque::<Action>::new();
            let mut in_flight: Option<(u64, Action)> = None;
            let mut request = 0_u64;
            let mut loading: Option<Generation> = None;
            let mut native_generation: Option<Generation> = None;
            let mut entry: Option<i64> = None;
            let mut progress = Instant::now();
            // Explicit subtitles and sidecars wait for FILE_LOADED of their own generation only.
            let mut pending: Option<(Generation, Vec<String>, Vec<Sidecar>)> = None;
            // Resume point and paused intent wait for FILE_LOADED of their own generation.
            let mut plan: Option<(Generation, Option<Stored>, bool)> = None;
            let mut refresh = false;
            // An accepted pause command samples engine state immediately.
            let mut confirm = false;
            // Values the engine has accepted, so opening a file only sends what differs.
            let mut applied: HashMap<String, String> = PROPERTY_DEFAULTS
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();
            // After a frame step the engine runs briefly before it pauses itself again.
            let mut stepping: Option<Instant> = None;
            // Play pressed during a step: the engine would pause itself again when the step ends.
            let mut resume: Option<Generation> = None;
            let mut late: Option<LateSound> = None;
            // What the engine's drawing was started with; `ffi` has the same at first.
            let mut copyless = true;
            // Since when an opened file has been waiting for the drawing to start again.
            let mut waiting: Option<Instant> = None;
            // When several picture values change together, the engine's renderer can miss the last
            // one and keep showing the older value.
            let (mut redraw, mut nudge): (Option<Instant>, bool) = (None, false);
            // Sound settings changed and were not yet compared with the engine's values.
            let mut sound_due = false;
            // When passthrough started without the device producing sound.
            let mut silent: Option<Instant> = None;
            let fail = |generation: Generation, message: String| {
                if let Ok(mut value) = view.lock()
                    && value.state.generation == generation
                {
                    value.state.apply(generation, PlaybackEvent::Failed);
                    value.error = Some(message.clone());
                    drop(value);
                    publish(EngineStatus::Failure(message));
                }
            };
            loop {
                if closing.load(Ordering::Acquire) {
                    break;
                }
                if backend.is_none() && again.swap(false, Ordering::AcqRel) {
                    if !publish(EngineStatus::Initializing) {
                        break;
                    }
                    match verify_runtime(&directory).and_then(|runtime| {
                        Backend::open(
                            &runtime,
                            closing.clone(),
                            notify.clone(),
                            frame.clone(),
                            shaders.as_deref(),
                        )
                    }) {
                        Ok(value) => {
                            let info = value.info();
                            let surface = value.surface.clone();
                            backend = Some(value);
                            copyless = true;
                            waiting = None;
                            publish(EngineStatus::Surface(surface));
                            publish(EngineStatus::Ready(info));
                        }
                        Err(error) => {
                            tracing::warn!(category = error.category(), "engine_unavailable");
                            if !publish(EngineStatus::Unavailable(error)) {
                                break;
                            }
                        }
                    }
                }
                let Some(engine) = backend.as_ref() else {
                    thread::park();
                    continue;
                };
                if stop.swap(false, Ordering::AcqRel) {
                    late = None;
                    actions.clear();
                    loading = None;
                    let _ = engine.command(u64::MAX - 1, &["stop".into()]);
                }
                while let Some(event) = engine.event() {
                    match event.id {
                        25 => {
                            engine.surface.rush(true);
                            if prepare(engine, &mut copyless) {
                                waiting = Some(Instant::now());
                            } else {
                                engine.go_on();
                            }
                        }
                        1 => {
                            closing.store(true, Ordering::Release);
                            notify();
                            break;
                        }
                        5 => {
                            if in_flight
                                .as_ref()
                                .is_some_and(|(id, _)| *id == event.request)
                                && let Some((_, action)) = in_flight.take()
                            {
                                if action.args.first().is_some_and(|a| a == SNAPSHOT) {
                                    settle(&writing);
                                }
                                refresh |= action.tracks;
                                if event.error >= 0 {
                                    if let [command, name, value] = action.args.as_slice()
                                        && command == "set"
                                        && let Some(known) = applied.get_mut(name)
                                    {
                                        known.clone_from(value);
                                    }
                                    if let Some(text) = action.done {
                                        publish(EngineStatus::Notice(text));
                                    }
                                    // Confirm an accepted pause change on this pass instead of
                                    // waiting for the next periodic sample (up to 250 ms).
                                    confirm |= action.args.first().is_some_and(|a| a == "set")
                                        && action.args.get(1).is_some_and(|a| a == "pause");
                                    continue;
                                }
                                if action.load {
                                    loading = None
                                }
                                // Sound values are compared on every sample; do not send a
                                // rejected one again and again.
                                if let [command, name, value] = action.args.as_slice()
                                    && command == "set"
                                    && SOUND_PROPERTIES.contains(&name.as_str())
                                {
                                    applied.insert(name.clone(), value.clone());
                                }
                                let message = action.message.map_or_else(
                                    || tr!("Playback command failed (code {}).", event.error),
                                    str::to_owned,
                                );
                                tracing::warn!(code = event.error, "engine_command_rejected");
                                if action.fatal {
                                    fail(action.generation, message);
                                } else {
                                    publish(EngineStatus::Failure(message));
                                }
                            }
                        }
                        6 => {
                            if let Some(generation) = loading {
                                native_generation = Some(generation);
                                entry = event.entry;
                            }
                        }
                        8 => {
                            if let Some(generation) = native_generation {
                                loading = None;
                                let duration = engine.number(c"duration");
                                let seekable = engine.flag(c"seekable");
                                // Graphs are cleared before each load, so none is active here.
                                let (has_video, backdrop) = read_picture(engine, false);
                                let decoder =
                                    engine.text(c"hwdec-current").unwrap_or_else(|| "no".into());
                                let title = engine.text(c"media-title").unwrap_or_default();
                                let artist =
                                    engine.text(c"metadata/by-key/artist").unwrap_or_default();
                                let mut art = None;
                                let mut missing_art = None;
                                if !has_video && backdrop == Backdrop::None {
                                    let tag = |name| engine.text(name).unwrap_or_default();
                                    let album_artist = tag(c"metadata/by-key/album_artist");
                                    let by = Some(album_artist).filter(|name| !name.is_empty());
                                    missing_art = ArtQuery::new(
                                        by.as_deref().unwrap_or(&artist),
                                        &tag(c"metadata/by-key/album"),
                                        &tag(c"metadata/by-key/title"),
                                    );
                                    let (media, folder) = view
                                        .lock()
                                        .map(|v| (v.state.media.clone(), v.art_folder.clone()))
                                        .unwrap_or_default();
                                    art = media
                                        .as_deref()
                                        .and_then(artwork::folder_image)
                                        .or_else(|| {
                                            artwork::cached(&folder?, missing_art.as_ref()?)
                                        })
                                        .and_then(|path| native_path_text(&path).ok());
                                }
                                let observed = read_tracks(engine);
                                let chapters = read_chapters(engine);
                                let delay = engine.number(c"sub-delay").unwrap_or(0.0);
                                if let Ok(mut value) = view.lock()
                                    && value.state.apply(
                                        generation,
                                        PlaybackEvent::Loaded { duration, seekable },
                                    )
                                {
                                    value.has_video = has_video;
                                    value.backdrop = backdrop;
                                    value.missing_art = missing_art.filter(|_| art.is_none());
                                    value.decoder = decoder;
                                    value.loads += 1;
                                    value.title = title;
                                    value.artist = artist;
                                    value.chapters = chapters;
                                    value.subtitle_delay = tracks::clamp_delay(delay);
                                    let mut follow = Vec::new();
                                    if value.visual != Visual::Off
                                        && !has_video
                                        && let Some(id) = playing_audio(engine)
                                    {
                                        follow.push(decoded_sound(generation));
                                        follow.push(set_graph(generation, value.visual, id));
                                    }
                                    if let Some(path) = &art {
                                        let shown = value.visual == Visual::Off;
                                        follow.push(add_artwork(generation, path, shown));
                                    }
                                    let (subtitles, found) = pending
                                        .take()
                                        .filter(|(owner, ..)| *owner == generation)
                                        .map(|(_, paths, found)| (paths, found))
                                        .unwrap_or_default();
                                    // Explicit subtitles take precedence over discovered sidecars.
                                    let languages: Vec<_> =
                                        found.iter().map(|item| item.language.clone()).collect();
                                    let chosen = if subtitles.is_empty() {
                                        tracks::sidecar_choice(
                                            &languages,
                                            &observed,
                                            &value.preferences,
                                        )
                                    } else {
                                        None
                                    };
                                    for (index, item) in found.iter().enumerate() {
                                        let flag = if chosen == Some(index) {
                                            "select"
                                        } else {
                                            "auto"
                                        };
                                        let mut args =
                                            vec!["sub-add", &item.path, flag, &item.title];
                                        if let Some(language) = &item.language {
                                            args.push(language);
                                        }
                                        follow.push(
                                            Action::new(generation, &args).tracks(SUBTITLE_FAILED),
                                        );
                                    }
                                    for (index, path) in subtitles.iter().enumerate() {
                                        let flag = if index == 0 { "select" } else { "auto" };
                                        follow.push(
                                            Action::new(
                                                generation,
                                                &["sub-add", path, flag, &file_title(path)],
                                            )
                                            .tracks(SUBTITLE_FAILED),
                                        );
                                    }
                                    if subtitles.is_empty()
                                        && chosen.is_none()
                                        && value.preferences.subtitle_mode == SubtitleMode::Always
                                        && let Some(id) = tracks::always_choice(
                                            &observed,
                                            &value.preferences.subtitle_languages,
                                        )
                                    {
                                        follow.push(
                                            Action::new(
                                                generation,
                                                &["set", "sid", &id.to_string()],
                                            )
                                            .tracks(TRACK_FAILED),
                                        );
                                    }
                                    value.tracks = observed;
                                    engine.surface.opened();
                                    follow.extend(sound_actions(&value, &applied));
                                    let (start, paused) = plan
                                        .take()
                                        .filter(|(owner, ..)| *owner == generation)
                                        .map(|(_, start, paused)| (start, paused))
                                        .unwrap_or_default();
                                    // Apply the saved position before unpausing, never after.
                                    let sample = resume::Sample {
                                        has_video,
                                        seekable,
                                        duration,
                                        position: Some(0.0),
                                        ended: false,
                                    };
                                    if let Some(stored) = start
                                        && let Some(seconds) = resume::apply(
                                            stored,
                                            stored.size,
                                            stored.modified_ms,
                                            sample,
                                            false,
                                        )
                                    {
                                        follow.push(Action::new(
                                            generation,
                                            &["seek", &seconds.to_string(), "absolute+exact"],
                                        ));
                                        value.resumed = Some((generation, seconds));
                                    }
                                    if let Some(late) =
                                        late.as_mut().filter(|l| l.generation == generation)
                                    {
                                        late.play = !paused;
                                        late.stage = Stage::Picture(false);
                                        late.since = Instant::now();
                                    } else if !paused {
                                        follow
                                            .push(Action::new(generation, &["set", "pause", "no"]));
                                    }
                                    for action in follow.into_iter().rev() {
                                        actions.push_front(action);
                                    }
                                    tracing::info!(tracks = value.tracks.len(), "media_loaded");
                                }
                                notify();
                            }
                        }
                        7 => {
                            if event.entry == entry
                                && let Some(generation) = native_generation
                            {
                                if loading == Some(generation) {
                                    loading = None;
                                }
                                match event.reason {
                                    Some(0) => {
                                        if let Ok(mut value) = view.lock() {
                                            value.state.apply(generation, PlaybackEvent::Ended);
                                        }
                                        notify();
                                    }
                                    Some(4) => fail(generation, PLAYBACK_FAILED.into()),
                                    _ => {}
                                }
                            }
                        }
                        // PLAYBACK_RESTART: the first picture is up.
                        21 => {
                            engine.surface.rush(false);
                            if let Some(late) = late.as_mut()
                                && native_generation == Some(late.generation)
                                && let Stage::Picture(shown) = &mut late.stage
                            {
                                *shown = true;
                            }
                        }
                        // SEEK, also the engine's own ones.
                        20 => engine.surface.rush(true),
                        24 => {
                            late = None;
                            loading = None;
                            actions.clear();
                            in_flight = None;
                            let _ = engine.command(u64::MAX - 1, &["stop".into()]);
                            let generation = view.lock().ok().map(|value| value.state.generation);
                            if let Some(generation) = generation {
                                fail(
                                    generation,
                                    "Playback event queue overflowed. Open the file again.".into(),
                                );
                            }
                        }
                        _ => {}
                    }
                }
                if closing.load(Ordering::Acquire) {
                    break;
                }
                if waiting.is_some_and(|since| {
                    !engine.surface.restarting() || since.elapsed() > RESTART_WAIT
                }) {
                    waiting = None;
                    engine.go_on();
                }
                // Admit one intent only when previous async commands have replied. File loads
                // themselves are serialized through FILE_LOADED/END_FILE, not reply timing alone.
                if in_flight.is_none() && actions.is_empty() {
                    let command = if let Ok(mut commands) = queue.lock() {
                        let open = matches!(commands.items.front(), Some(Command::Open { .. }));
                        // Only another file may interrupt the short wait for the sound device.
                        // Anything else would be undone when playback begins.
                        if open && (loading.is_some() || !engine.surface.ready())
                            || !open && late.is_some()
                        {
                            None
                        } else {
                            commands.items.pop_front()
                        }
                    } else {
                        None
                    };
                    if let Some(command) = command {
                        match command {
                            Command::Open {
                                generation,
                                path,
                                software,
                                subtitles,
                                start,
                                paused,
                            } => match local_path(&path) {
                                Ok(native) => {
                                    let (settings, preferences, style, device, sound) = view
                                        .lock()
                                        .map(|v| {
                                            (
                                                v.transport,
                                                v.preferences.clone(),
                                                v.subtitle_style.clone(),
                                                v.audio_device.clone(),
                                                wanted_sound(&v, false),
                                            )
                                        })
                                        .unwrap_or_default();
                                    silent = None;
                                    // A saved device can be unplugged; opening it would be silent.
                                    let device = available_device(engine, &device);
                                    // An open device goes on to the next file. Encoded sound is
                                    // agreed with the device itself.
                                    let passthrough = view
                                        .lock()
                                        .is_ok_and(|v| v.sound.passthrough != Default::default());
                                    let wait = !passthrough
                                        && engine
                                            .text(c"current-ao")
                                            .is_none_or(|ao| ao.is_empty() || ao == NO_OUTPUT);
                                    late = wait.then(|| LateSound {
                                        generation,
                                        play: false,
                                        stage: Stage::Loading,
                                        since: Instant::now(),
                                    });
                                    for (name, default) in PROPERTY_DEFAULTS {
                                        let wanted = match *name {
                                            "audio-device" => device.clone(),
                                            OUTPUT if wait => NO_OUTPUT.to_owned(),
                                            name => sound
                                                .iter()
                                                .find(|(key, _)| *key == name)
                                                .map(|(_, value)| value.clone())
                                                .or_else(|| style_property(&style, name))
                                                .unwrap_or_else(|| (*default).to_owned()),
                                        };
                                        if applied.get(*name) != Some(&wanted) {
                                            actions.push_back(Action::new(
                                                generation,
                                                &["set", name, &wanted],
                                            ));
                                        }
                                    }
                                    stepping = None;
                                    resume = None;
                                    let explicit_paths: Vec<String> = subtitles
                                        .iter()
                                        .filter_map(|path| subtitle_path(path).ok())
                                        .take(tracks::MAX_SIDECARS)
                                        .collect();
                                    if explicit_paths.len() < subtitles.len() {
                                        publish(EngineStatus::Failure(SUBTITLE_FAILED.into()));
                                    }
                                    let (mut sidecars, truncated) =
                                        sidecars(std::path::Path::new(&native), &explicit_paths);
                                    if truncated {
                                        publish(EngineStatus::Notice(
                                            "This folder has many files, so matching subtitles were not searched. Use Subtitles > Load subtitle file.".into(),
                                        ));
                                    }
                                    let folder =
                                        view.lock().ok().and_then(|v| v.subtitle_folder.clone());
                                    if let Some(folder) = folder {
                                        sidecars.extend(downloaded(
                                            std::path::Path::new(&native),
                                            &folder,
                                        ));
                                    }
                                    pending = Some((generation, explicit_paths, sidecars));
                                    plan = Some((generation, start, paused));
                                    let setup = [
                                        vec!["set".to_owned(), "aid".into(), "auto".into()],
                                        // A visual switches the video track off.
                                        vec!["set".into(), "vid".into(), "auto".into()],
                                        vec![
                                            "set".into(),
                                            "sid".into(),
                                            if preferences.subtitle_mode == SubtitleMode::Off {
                                                "no".into()
                                            } else {
                                                "auto".into()
                                            },
                                        ],
                                        // Validated language codes cannot contain list separators.
                                        vec![
                                            "set".into(),
                                            "alang".into(),
                                            preferences.audio_languages.join(","),
                                        ],
                                        vec![
                                            "set".into(),
                                            "slang".into(),
                                            preferences.subtitle_languages.join(","),
                                        ],
                                        vec!["set".into(), "sub-delay".into(), "0".into()],
                                    ];
                                    for args in setup {
                                        actions.push_back(Action {
                                            generation,
                                            args,
                                            load: false,
                                            fatal: false,
                                            message: None,
                                            tracks: false,
                                            done: None,
                                        });
                                    }
                                    for args in [
                                        vec!["set".into(), "pause".into(), "yes".into()],
                                        vec![
                                            "set".into(),
                                            "hwdec".into(),
                                            if software { "no".into() } else { "auto".into() },
                                        ],
                                        vec![
                                            "set".into(),
                                            "volume".into(),
                                            settings.volume.to_string(),
                                        ],
                                        vec![
                                            "set".into(),
                                            "mute".into(),
                                            if settings.muted {
                                                "yes".into()
                                            } else {
                                                "no".into()
                                            },
                                        ],
                                        vec![
                                            "set".into(),
                                            "speed".into(),
                                            settings.speed.to_string(),
                                        ],
                                        vec!["loadfile".into(), native, "replace".into()],
                                    ] {
                                        let load = args[0] == "loadfile";
                                        actions.push_back(Action {
                                            generation,
                                            args,
                                            load,
                                            fatal: true,
                                            message: None,
                                            tracks: false,
                                            done: None,
                                        });
                                    }
                                }
                                Err(message) => {
                                    let _ = engine.command(u64::MAX - 1, &["stop".into()]);
                                    fail(generation, message);
                                }
                            },
                            Command::Pause(generation, paused) => {
                                resume = (!paused && stepping.is_some()).then_some(generation);
                                if resume.is_none() {
                                    stepping = None;
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", "pause", if paused { "yes" } else { "no" }],
                                    ));
                                }
                            }
                            Command::Track(generation, kind, id) => {
                                let valid = view.lock().is_ok_and(|value| {
                                    value.state.generation == generation
                                        && value.state.phase == Phase::Ready
                                        && id.is_none_or(|id| {
                                            tracks::contains(&value.tracks, kind, id)
                                        })
                                });
                                let property = match kind {
                                    TrackKind::Audio => Some("aid"),
                                    TrackKind::Subtitle => Some("sid"),
                                    TrackKind::Video => None,
                                };
                                let graph = applied.get(GRAPH).is_some_and(|g| !g.is_empty());
                                match property {
                                    Some("aid") if valid && graph => {
                                        let visual =
                                            view.lock().map(|v| v.visual).unwrap_or_default();
                                        if let Some(id) = id {
                                            actions.push_back(
                                                set_graph(generation, visual, id)
                                                    .tracks(TRACK_FAILED),
                                            );
                                        }
                                    }
                                    Some(property) if valid => {
                                        let value =
                                            id.map_or_else(|| "no".into(), |id| id.to_string());
                                        actions.push_back(
                                            Action::new(generation, &["set", property, &value])
                                                .tracks(TRACK_FAILED),
                                        );
                                    }
                                    _ => {
                                        publish(EngineStatus::Failure(
                                            "That track is no longer available.".into(),
                                        ));
                                    }
                                }
                            }
                            Command::AddSubtitle(generation, path) => {
                                let current = view.lock().is_ok_and(|value| {
                                    value.state.generation == generation
                                        && value.state.phase == Phase::Ready
                                });
                                match subtitle_path(&path) {
                                    Ok(path) if current => actions.push_back(
                                        Action::new(
                                            generation,
                                            &["sub-add", &path, "select", &file_title(&path)],
                                        )
                                        .tracks(SUBTITLE_FAILED),
                                    ),
                                    Ok(_) => {}
                                    Err(message) => {
                                        publish(EngineStatus::Failure(message));
                                    }
                                }
                            }
                            Command::Artwork(generation, path) => {
                                let wanted = view.lock().is_ok_and(|mut value| {
                                    value.state.generation == generation
                                        && value.state.phase == Phase::Ready
                                        && !value.has_video
                                        && value.missing_art.take().is_some()
                                });
                                if wanted && let Ok(path) = native_path_text(&path) {
                                    let graph =
                                        applied.get(GRAPH).is_some_and(|g| g.contains("[vo]"));
                                    actions.push_back(add_artwork(generation, &path, !graph));
                                }
                            }
                            Command::SubtitleDelay(generation, seconds) => {
                                let value = tracks::clamp_delay(seconds);
                                actions.push_back(Action::new(
                                    generation,
                                    &["set", "sub-delay", &format!("{value:.1}")],
                                ));
                            }
                            Command::SubtitlePosition(percent) => {
                                let generation = view.lock().map(|v| v.state.generation).ok();
                                if let Some(generation) = generation {
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", "sub-pos", &percent.min(100).to_string()],
                                    ));
                                }
                            }
                            Command::Picture(generation, picture) => {
                                redraw = Some(Instant::now());
                                let size = |name| engine.number(name).unwrap_or(0.0) as u32;
                                let (width, height) = decoded_size(engine).unwrap_or_default();
                                let video = Decoded {
                                    width,
                                    height,
                                    whole: (
                                        size(c"video-dec-params/w"),
                                        size(c"video-dec-params/h"),
                                    ),
                                    origin: (
                                        size(c"video-dec-params/crop-x"),
                                        size(c"video-dec-params/crop-y"),
                                    ),
                                    pixel_aspect: engine
                                        .number(c"video-dec-params/par")
                                        .unwrap_or(1.0),
                                    rotation: size(c"video-dec-params/rotate"),
                                };
                                let mut values = picture.engine(video);
                                // Filters run in main memory. A decoder that keeps frames on the
                                // graphics card has to copy them back first.
                                let filtered = values
                                    .iter()
                                    .any(|(name, v)| *name == "vf" && !v.is_empty());
                                if filtered {
                                    // They would also mirror what the decoder adds, so let it cut
                                    // that away itself.
                                    values = picture.engine(Decoded {
                                        whole: (width, height),
                                        origin: (0, 0),
                                        ..video
                                    });
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", &CROPPING.to_string_lossy(), ""],
                                    ));
                                }
                                if filtered
                                    && engine
                                        .text(c"hwdec-current")
                                        .is_some_and(|d| d != "no" && !d.ends_with("-copy"))
                                {
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", "hwdec", "auto-copy"],
                                    ));
                                }
                                for (name, value) in values {
                                    if applied.get(name) != Some(&value) {
                                        actions.push_back(Action::new(
                                            generation,
                                            &["set", name, &value],
                                        ));
                                    }
                                }
                            }
                            Command::AudioDelay(generation, seconds) => {
                                actions.push_back(Action::new(
                                    generation,
                                    &["set", "audio-delay", &format!("{seconds:.2}")],
                                ));
                            }
                            Command::Loop(generation, points) => {
                                for (name, value) in
                                    [("ab-loop-a", points.start), ("ab-loop-b", points.end)]
                                {
                                    let value =
                                        value.map_or("no".to_owned(), |v| format!("{v:.3}"));
                                    actions
                                        .push_back(Action::new(generation, &["set", name, &value]));
                                }
                            }
                            Command::Step(generation, forward) => {
                                stepping = Some(Instant::now());
                                resume = None;
                                actions.push_back(Action::new(
                                    generation,
                                    &[if forward {
                                        "frame-step"
                                    } else {
                                        "frame-back-step"
                                    }],
                                ));
                            }
                            Command::Snapshot(generation, directory) => {
                                let media = view.lock().ok().and_then(|v| v.state.media.clone());
                                let position = engine.number(c"time-pos");
                                match snapshot_path(&directory, media.as_deref(), position) {
                                    Some((path, name)) => {
                                        let mut action = Action::new(
                                            generation,
                                            &[SNAPSHOT, &path, "subtitles"],
                                        );
                                        action.message = Some(SNAPSHOT_FAILED);
                                        action.done = Some(tr!("Snapshot saved: {}", name));
                                        actions.push_back(action);
                                    }
                                    None => {
                                        settle(&writing);
                                        publish(EngineStatus::Failure(SNAPSHOT_FAILED.into()));
                                    }
                                }
                            }
                            Command::Sound => {
                                // A sample below sends what differs, once the engine is free.
                                sound_due = true;
                            }
                            Command::SubtitleStyle => {
                                let current = view.lock().ok().map(|v| {
                                    let external = v.tracks.iter().any(|t| {
                                        t.kind == TrackKind::Subtitle
                                            && t.selected
                                            && t.info.external
                                    });
                                    (v.state.generation, v.subtitle_style.clone(), external)
                                });
                                if let Some((generation, style, external)) = current {
                                    let encoding = applied.get("sub-codepage").cloned();
                                    for (name, _) in PROPERTY_DEFAULTS {
                                        if let Some(value) = style_property(&style, name)
                                            && applied.get(*name) != Some(&value)
                                        {
                                            actions.push_back(Action::new(
                                                generation,
                                                &["set", name, &value],
                                            ));
                                        }
                                    }
                                    // The encoding is used while a file loads, so load it again.
                                    if external && encoding.as_deref() != Some(style.encoding) {
                                        actions.push_back(
                                            Action::new(generation, &["sub-reload"])
                                                .tracks(SUBTITLE_FAILED),
                                        );
                                    }
                                }
                            }
                            Command::AudioDevice => {
                                let current = view
                                    .lock()
                                    .ok()
                                    .map(|v| (v.state.generation, v.audio_device.clone()));
                                if let Some((generation, device)) = current {
                                    let device = available_device(engine, &device);
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", "audio-device", &device],
                                    ));
                                }
                            }
                            Command::Visual => {
                                let current = view
                                    .lock()
                                    .ok()
                                    .filter(|v| v.state.phase == Phase::Ready && !v.has_video)
                                    .map(|v| {
                                        (v.state.generation, v.visual, artwork_track(&v.tracks))
                                    });
                                let graph = applied.get(GRAPH).is_some_and(|g| !g.is_empty());
                                if let Some((generation, visual, artwork)) = current
                                    && (graph || visual != Visual::Off)
                                    && let Some(id) = playing_audio(engine)
                                {
                                    actions.push_back(decoded_sound(generation));
                                    actions.push_back(set_graph(generation, visual, id));
                                    if visual == Visual::Off
                                        && let Some(id) = artwork
                                    {
                                        actions.push_back(Action::new(
                                            generation,
                                            &["set", "vid", &id.to_string()],
                                        ));
                                    }
                                }
                            }
                            Command::RefreshDevices => {
                                let devices = read_devices(engine);
                                if let Ok(mut value) = view.lock() {
                                    value.audio_devices = devices;
                                }
                                notify();
                            }
                            Command::Information(generation) => {
                                let information = read_information(engine);
                                if let Ok(mut value) = view.lock()
                                    && value.state.generation == generation
                                {
                                    value.information = Some((generation, information));
                                    value.engine_values = read_values(engine);
                                }
                                notify();
                            }
                            Command::Settings(settings) => {
                                let generation = view.lock().map(|v| v.state.generation).ok();
                                if let Some(generation) = generation {
                                    for (name, value) in [
                                        ("volume", settings.volume.to_string()),
                                        (
                                            "mute",
                                            if settings.muted {
                                                "yes".into()
                                            } else {
                                                "no".into()
                                            },
                                        ),
                                        ("speed", settings.speed.to_string()),
                                    ] {
                                        actions.push_back(Action::new(
                                            generation,
                                            &["set", name, &value],
                                        ));
                                    }
                                }
                            }
                            Command::Seek(generation, seconds) => {
                                let seekable = view.lock().is_ok_and(|value| {
                                    value.state.generation == generation
                                        && value.state.phase == Phase::Ready
                                        && value.state.seekable
                                });
                                if seekable {
                                    actions.push_back(Action::new(
                                        generation,
                                        &["seek", &seconds.to_string(), "absolute+exact"],
                                    ));
                                }
                            }
                        }
                    }
                }
                if in_flight.is_none()
                    && let Some(action) = actions.pop_front()
                {
                    let current = view
                        .lock()
                        .is_ok_and(|value| value.state.generation == action.generation);
                    if current {
                        let Some(next) = request.checked_add(1) else {
                            break;
                        };
                        request = next;
                        if action.args.first().is_some_and(|name| name == "seek") {
                            // Its event comes after the engine has begun.
                            engine.surface.rush(true);
                        }
                        match engine.command(request, &action.args) {
                            Ok(()) => {
                                if action.load {
                                    loading = Some(action.generation);
                                }
                                in_flight = Some((request, action));
                            }
                            Err(error) => {
                                if action.fatal {
                                    fail(action.generation, error.to_string());
                                } else {
                                    publish(EngineStatus::Failure(error.to_string()));
                                }
                            }
                        }
                    }
                }
                let ready = view.lock().is_ok_and(|value| {
                    value.state.phase == Phase::Ready
                        && Some(value.state.generation) == native_generation
                });
                let rebuilding = in_flight
                    .iter()
                    .map(|(_, action)| action)
                    .chain(&actions)
                    .any(|action| action.args.get(1).is_some_and(|name| name == GRAPH));
                // A pause that is still on its way: until it takes effect the engine reads as playing
                // at the end of the file, which would turn a frame step into a finished item.
                let pausing = in_flight
                    .iter()
                    .map(|(_, action)| action)
                    .chain(&actions)
                    .any(|action| action.args == ["set", "pause", "yes"]);
                // Opening a file applies the sound settings itself.
                sound_due &= ready;
                // The engine holds the file open at its end, so no END_FILE arrives. A user who
                // is paused on the last frame has not finished the item.
                // Rebuilding the audio output also reads as the end for a moment.
                if ready
                    && !(rebuilding && (in_flight.is_some() || !actions.is_empty()))
                    && engine.flag(c"eof-reached")
                    && !pausing
                    && !engine.flag(c"pause")
                    && let Some(generation) = native_generation
                {
                    // Only a decoded frame of this file sets the decoder parameters: `video-params`
                    // can come from the container, and the output keeps the previous file\'s.
                    let decoded = engine.number(c"video-dec-params/w").is_some()
                        || engine.number(c"audio-params/samplerate").is_some();
                    // Playing on after a step makes the end of the file a real end.
                    if stepping.is_some() && resume.is_none() {
                        // Stepping onto the last frame stays there, like pausing at the end.
                        actions.push_back(Action::new(generation, &["set", "pause", "yes"]));
                        stepping = None;
                    } else if decoded {
                        if let Ok(mut value) = view.lock() {
                            value.state.apply(generation, PlaybackEvent::Ended);
                        }
                        // Release the audio device's active stream while the frame stays up.
                        actions.push_back(Action::new(generation, &["set", "pause", "yes"]));
                        notify();
                    } else {
                        fail(generation, PLAYBACK_FAILED.into());
                    }
                }
                if let Some(wait) = late.as_mut()
                    && in_flight.is_none()
                    && actions.is_empty()
                {
                    let generation = wait.generation;
                    let current = view.lock().is_ok_and(|v| {
                        v.state.generation == generation && v.state.phase == Phase::Ready
                    });
                    let waited = wait.since.elapsed();
                    let next = match wait.stage {
                        // Without a load on its way the file failed or was replaced.
                        Stage::Loading => loading.is_some().then_some(Stage::Loading),
                        _ if !current => None,
                        Stage::Picture(shown) => {
                            let video = engine.number(c"current-tracks/video/id").is_some();
                            if shown || !video || waited >= PICTURE_WAIT {
                                actions.push_back(Action::new(
                                    generation,
                                    &["set", OUTPUT, DEVICE_OUTPUT],
                                ));
                                wait.since = Instant::now();
                                Some(Stage::Device)
                            } else {
                                Some(wait.stage)
                            }
                        }
                        Stage::Device => {
                            let ready = engine.text(c"current-ao").as_deref()
                                == Some(DEVICE_OUTPUT)
                                || engine.number(c"current-tracks/audio/id").is_none();
                            if !ready && waited < DEVICE_WAIT {
                                Some(Stage::Device)
                            } else if wait.play {
                                actions.push_back(Action::new(generation, &["set", "pause", "no"]));
                                Some(Stage::Starting)
                            } else {
                                None
                            }
                        }
                        Stage::Starting => None,
                    };
                    match next {
                        Some(stage) => wait.stage = stage,
                        None => late = None,
                    }
                }
                if let Some(generation) = resume
                    && in_flight.is_none()
                    && actions.is_empty()
                    && stepping.is_none_or(|since| {
                        engine.flag(c"pause") || since.elapsed() >= Duration::from_secs(2)
                    })
                {
                    actions.push_back(Action::new(generation, &["set", "pause", "no"]));
                    resume = None;
                    stepping = None;
                }
                if in_flight.is_none()
                    && actions.is_empty()
                    && redraw.is_some_and(|since| since.elapsed() >= REDRAW_DELAY)
                {
                    redraw = None;
                    if let Ok(value) = view.lock() {
                        // Only a further write that changes something refreshes the renderer.
                        // These differences are far too small to see.
                        nudge = !nudge;
                        let hue = f64::from(value.picture.colors.hue);
                        let step = if nudge { 0.001 } else { 0.002 };
                        for (name, base) in [("hue", hue), ("deband-grain", 32.0)] {
                            actions.push_back(Action::new(
                                value.state.generation,
                                &["set", name, &format!("{:.3}", base + step)],
                            ));
                        }
                    }
                }
                let settling = stepping.is_some_and(|since| {
                    since.elapsed() < Duration::from_millis(500)
                        || (since.elapsed() < Duration::from_secs(2) && !engine.flag(c"pause"))
                });
                if !settling && resume.is_none() {
                    stepping = None;
                }
                let playing = view
                    .lock()
                    .is_ok_and(|value| value.state.phase == Phase::Ready && !value.state.paused);
                if progress.elapsed() >= Duration::from_millis(250)
                    || (!playing && in_flight.is_none())
                    || std::mem::take(&mut confirm)
                    || (sound_due && in_flight.is_none() && actions.is_empty())
                {
                    if let Some(generation) = native_generation {
                        let ready = view.lock().is_ok_and(|value| {
                            value.state.phase == Phase::Ready
                                && value.state.generation == generation
                        });
                        if ready {
                            let position = engine.number(c"time-pos");
                            // The engine unpauses itself briefly to show a step. Reporting that
                            // would turn a Play press into Pause.
                            // Waiting for the sound device is not a pause either.
                            let starting = late.is_some_and(|wait| wait.play);
                            let paused = stepping.is_some() || !starting && engine.flag(c"pause");
                            let decoder =
                                engine.text(c"hwdec-current").unwrap_or_else(|| "no".into());
                            let graph = applied.get(GRAPH).is_some_and(|g| g.contains("[vo]"));
                            let (has_video, backdrop) = read_picture(engine, graph);
                            let audio_output = engine.text(c"current-ao").unwrap_or_default();
                            let confirmed_transport = TransportSettings {
                                volume: engine.number(c"volume").unwrap_or(70.0),
                                muted: engine.flag(c"mute"),
                                speed: engine.number(c"speed").unwrap_or(1.0),
                            };
                            let delay = engine.number(c"sub-delay").unwrap_or(0.0);
                            let counter = |name: &std::ffi::CStr| {
                                engine.number(name).map_or(0, |value| value.max(0.0) as u64)
                            };
                            let frame_counters = has_video.then(|| FrameCounters {
                                dropped: counter(c"frame-drop-count"),
                                decoder_dropped: counter(c"decoder-frame-drop-count"),
                                delayed: counter(c"vo-delayed-frame-count"),
                            });
                            let av_offset = has_video.then(|| engine.number(c"avsync")).flatten();
                            let video_codec = engine.text(c"video-codec").unwrap_or_default();
                            let audio_delay = engine.number(c"audio-delay").unwrap_or(0.0);
                            let loop_points = LoopPoints {
                                start: engine.number(c"ab-loop-a"),
                                end: engine.number(c"ab-loop-b"),
                            };
                            let engine_picture =
                                [c"video-aspect-override", c"video-crop", c"video-zoom"]
                                    .map(|name| engine.text(name).unwrap_or_default());
                            let sound = engine.number(c"current-tracks/audio/id").is_some();
                            let count = engine.number(c"track-list/count").map_or(0, |count| {
                                (count.max(0.0) as usize).min(tracks::MAX_TRACKS)
                            });
                            let encoded = engine
                                .text(c"audio-params/format")
                                .is_some_and(|format| format.starts_with("spdif"));
                            let mut notice = None;
                            // Reads above can overlap a newer UI open. Gate every sampled field
                            // under the current generation/phase, including pause without time-pos.
                            if let Ok(mut value) = view.lock()
                                && value
                                    .state
                                    .apply(generation, PlaybackEvent::PauseObserved { paused })
                            {
                                if let Some(position) = position {
                                    value.state.apply(
                                        generation,
                                        PlaybackEvent::Progress { position, paused },
                                    );
                                }
                                value.decoder = decoder;
                                value.has_video = has_video;
                                value.backdrop = backdrop;
                                // The stand-in is no output a person could hear.
                                value.audio_output = if audio_output == NO_OUTPUT {
                                    String::new()
                                } else {
                                    audio_output
                                };
                                value.confirmed_transport = confirmed_transport;
                                value.subtitle_delay = tracks::clamp_delay(delay);
                                value.frame_counters = frame_counters;
                                value.av_offset = av_offset;
                                value.video_codec = video_codec;
                                value.audio_delay = adjust::clamp_audio_delay(audio_delay);
                                value.loop_points = loop_points;
                                value.engine_picture = engine_picture;
                                // The engine drops the audio track when its device goes away.
                                // Sound cannot be switched off in the app, so this is a loss.
                                if !sound
                                    && applied.get("audio-device").is_some_and(|d| d != "auto")
                                    && value.tracks.iter().any(|t| t.kind == TrackKind::Audio)
                                {
                                    applied.insert("audio-device".into(), "auto".into());
                                    // Without a graph the engine picks the track itself again.
                                    let graph = applied.get(GRAPH).is_some_and(|g| !g.is_empty());
                                    if graph {
                                        actions.push_back(Action::new(
                                            generation,
                                            &["set", GRAPH, ""],
                                        ));
                                    }
                                    actions.push_back(Action::new(
                                        generation,
                                        &["set", "audio-device", "auto"],
                                    ));
                                    let mut action =
                                        Action::new(generation, &["set", "aid", "auto"])
                                            .tracks(TRACK_FAILED);
                                    action.done = Some(DEVICE_LOST.into());
                                    actions.push_back(action);
                                    if graph && let Some(position) = position {
                                        actions.push_back(Action::new(
                                            generation,
                                            &["seek", &position.to_string(), "absolute+exact"],
                                        ));
                                    }
                                }
                                refresh |= value.tracks.len() != count;
                                // A device that cannot take encoded sound stays silent, and the
                                // file would wait for it forever.
                                let waiting = !paused && encoded && value.audio_output.is_empty();
                                silent = waiting.then(|| silent.unwrap_or_else(Instant::now));
                                if silent.is_some_and(|since| since.elapsed() >= PASSTHROUGH_WAIT) {
                                    silent = None;
                                    value.passthrough_refused = true;
                                    notice = Some(PASSTHROUGH_REFUSED);
                                }
                                if actions.is_empty() && in_flight.is_none() {
                                    actions.extend(sound_actions(&value, &applied));
                                    sound_due = false;
                                }
                            }
                            if let Some(text) = notice {
                                publish(EngineStatus::Notice(text.into()));
                            }
                            notify();
                        }
                    }
                    progress = Instant::now();
                }
                if refresh && in_flight.is_none() {
                    refresh = false;
                    if let Some(generation) = native_generation {
                        let observed = read_tracks(engine);
                        if let Ok(mut value) = view.lock()
                            && value.state.generation == generation
                            && value.state.phase == Phase::Ready
                        {
                            let lost =
                                [TrackKind::Audio, TrackKind::Subtitle]
                                    .into_iter()
                                    .any(|kind| {
                                        tracks::selected(&value.tracks, kind).is_some_and(|id| {
                                            !tracks::contains(&observed, kind, id)
                                        })
                                    });
                            value.tracks = observed;
                            drop(value);
                            if lost {
                                publish(EngineStatus::Notice(
                                    "The selected track is no longer available.".into(),
                                ));
                            }
                            notify();
                        }
                    }
                }
                // A property sample above can confirm unpause. Recompute before parking:
                // using the pre-sample paused state could sleep indefinitely without observers.
                let playing = view
                    .lock()
                    .is_ok_and(|value| value.state.phase == Phase::Ready && !value.state.paused);
                let pending = queue
                    .lock()
                    .is_ok_and(|commands| !commands.items.is_empty());
                if playing
                    || loading.is_some()
                    || in_flight.is_some()
                    || pending
                    || refresh
                    || settling
                    || resume.is_some()
                    || sound_due
                    || redraw.is_some()
                    || late.is_some()
                    || waiting.is_some()
                    || !actions.is_empty()
                {
                    thread::park_timeout(Duration::from_millis(if playing { 25 } else { 10 }));
                } else {
                    thread::park();
                }
            }
            closing.store(true, Ordering::Release);
            if let Some(engine) = backend.as_ref() {
                engine.shutdown();
            }
            drop(backend);
            tracing::info!("engine_stopped");
            publish(EngineStatus::Stopped);
        };
        let thread = thread::Builder::new()
            .name("playback-engine".into())
            .spawn(run)
            .map_err(EngineError::WorkerStart)?;
        Ok(Self {
            commands,
            snapshot,
            events: Some(events),
            shutdown,
            stop_playback,
            retry,
            snapshots,
            thread: Some(thread),
        })
    }
    pub fn snapshot(&self) -> Option<PlaybackSnapshot> {
        self.snapshot.try_lock().ok().map(|value| value.clone())
    }
    pub fn try_status(&self) -> Option<EngineStatus> {
        self.events.as_ref()?.try_recv().ok()
    }
    fn wake(&self) {
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
    pub fn open(&self, path: PathBuf, software: bool) -> bool {
        self.open_with_subtitles(path, software, Vec::new())
    }
    /// Open media and attach explicit subtitles once this generation has loaded.
    pub fn open_with_subtitles(
        &self,
        path: PathBuf,
        software: bool,
        subtitles: Vec<PathBuf>,
    ) -> bool {
        self.open_item(OpenRequest {
            path,
            software,
            subtitles,
            ..OpenRequest::default()
        })
        .is_some()
    }
    /// Open one item; returns the generation that owns it so the caller can match later
    /// end/failure observations to the queue entry it opened.
    pub fn open_item(&self, request: OpenRequest) -> Option<Generation> {
        let OpenRequest {
            path,
            software,
            subtitles,
            start,
            paused,
        } = request;
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        let mut queue = briefly(&self.commands)?;
        if queue
            .items
            .iter()
            .filter(|command| !matches!(command, Command::Open { .. }))
            .count()
            >= 128
        {
            return None;
        }
        let mut value = briefly(&self.snapshot)?;
        let generation = value.state.open(path.clone())?;
        queue
            .items
            .retain(|command| !matches!(command, Command::Open { .. }));
        value.error = None;
        value.has_video = false;
        value.decoder.clear();
        value.audio_output.clear();
        value.title.clear();
        value.artist.clear();
        value.tracks.clear();
        value.subtitle_delay = 0.0;
        value.resumed = None;
        value.frame_counters = None;
        value.av_offset = None;
        clear_item(&mut value);
        queue.items.push_back(Command::Open {
            generation,
            path,
            software,
            subtitles,
            start,
            paused,
        });
        drop(value);
        drop(queue);
        self.wake();
        Some(generation)
    }
    pub fn set_transport(&self, settings: TransportSettings) -> bool {
        if !settings.valid() {
            return false;
        }
        self.push(Command::Settings(settings))
    }
    pub fn pause(&self, paused: bool) -> bool {
        let Some(value) = self.snapshot() else {
            return false;
        };
        if value.state.phase != Phase::Ready {
            return false;
        }
        self.push(Command::Pause(value.state.generation, paused))
    }
    /// Select an audio or subtitle track of the current item; `None` turns subtitles off.
    pub fn select_track(&self, kind: TrackKind, id: Option<i64>) -> bool {
        let Some(value) = self.snapshot() else {
            return false;
        };
        let known = id.map_or(kind == TrackKind::Subtitle, |id| {
            tracks::contains(&value.tracks, kind, id)
        });
        if value.state.phase != Phase::Ready || kind == TrackKind::Video || !known {
            return false;
        }
        self.push(Command::Track(value.state.generation, kind, id))
    }
    /// Load and select an external subtitle for the current item only.
    pub fn add_subtitle(&self, path: PathBuf) -> bool {
        let Some(value) = self.snapshot() else {
            return false;
        };
        if value.state.phase != Phase::Ready {
            return false;
        }
        self.push(Command::AddSubtitle(value.state.generation, path))
    }
    /// Request an absolute subtitle delay, clamped to +/-60 s in 0.1 s steps.
    pub fn set_subtitle_delay(&self, seconds: f64) -> bool {
        let Some(value) = self.snapshot() else {
            return false;
        };
        if value.state.phase != Phase::Ready || !seconds.is_finite() {
            return false;
        }
        self.push(Command::SubtitleDelay(
            value.state.generation,
            tracks::clamp_delay(seconds),
        ))
    }
    /// Move subtitles up so visible controls do not cover them; 100 is the normal position.
    pub fn set_subtitle_position(&self, percent: u8) -> bool {
        self.push(Command::SubtitlePosition(percent.min(100)))
    }
    /// Generation of a file that is open, including one held on its last frame.
    fn open_generation(&self, ended: bool) -> Option<Generation> {
        let state = self.snapshot()?.state;
        (state.phase == Phase::Ready || (ended && state.phase == Phase::Ended))
            .then_some(state.generation)
    }
    /// Change aspect ratio, crop and zoom of the current video.
    pub fn set_picture(&self, picture: Picture) -> bool {
        let Some(generation) = self.open_generation(true) else {
            return false;
        };
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        if value.state.generation != generation {
            return false;
        }
        value.picture = picture;
        drop(value);
        self.push(Command::Picture(generation, picture))
    }
    /// Saved sound effects. They apply at once and to every later file.
    pub fn set_sound(&self, sound: SoundSettings) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        if value.sound.passthrough != sound.passthrough {
            value.passthrough_refused = false;
        }
        value.sound = sound;
        drop(value);
        self.push(Command::Sound)
    }
    /// Stereo mode and pitch of the current item.
    pub fn set_file_sound(&self, sound: FileSound) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        if value.state.phase != Phase::Ready {
            return false;
        }
        value.file_sound = sound;
        drop(value);
        self.push(Command::Sound)
    }
    pub fn set_audio_delay(&self, seconds: f64) -> bool {
        self.open_generation(false).is_some_and(|generation| {
            self.push(Command::AudioDelay(
                generation,
                adjust::clamp_audio_delay(seconds),
            ))
        })
    }
    pub fn set_loop(&self, points: LoopPoints) -> bool {
        self.open_generation(false)
            .is_some_and(|generation| self.push(Command::Loop(generation, points)))
    }
    /// Pause and show the next or previous video frame.
    pub fn step_frame(&self, forward: bool) -> bool {
        self.open_generation(false)
            .is_some_and(|generation| self.push(Command::Step(generation, forward)))
    }
    pub fn snapshot_picture(&self, directory: PathBuf) -> bool {
        let Some(generation) = self.open_generation(true) else {
            return false;
        };
        // Counted first: the engine may answer before this returns.
        self.snapshots.fetch_add(1, Ordering::AcqRel);
        let sent = self.push(Command::Snapshot(generation, directory));
        if !sent {
            settle(&self.snapshots);
        }
        sent
    }
    pub fn set_subtitle_style(&self, style: SubtitleStyle) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        value.subtitle_style = style;
        drop(value);
        self.push(Command::SubtitleStyle)
    }
    pub fn set_audio_device(&self, name: String) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        value.audio_device = name;
        value.passthrough_refused = false;
        drop(value);
        self.push(Command::AudioDevice)
    }
    /// Folders for covers and subtitles found online.
    pub fn set_folders(&self, art: Option<PathBuf>, subtitles: Option<PathBuf>) {
        if let Ok(mut value) = self.snapshot.lock() {
            value.art_folder = art;
            value.subtitle_folder = subtitles;
        }
    }
    pub fn show_artwork(&self, generation: Generation, path: PathBuf) -> bool {
        self.push(Command::Artwork(generation, path))
    }
    /// Choose the moving picture for files without video, now and from now on.
    pub fn set_visual(&self, visual: Visual) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        value.visual = visual;
        drop(value);
        self.push(Command::Visual)
    }
    pub fn refresh_audio_devices(&self) -> bool {
        self.push(Command::RefreshDevices)
    }
    pub fn request_information(&self) -> bool {
        self.open_generation(true)
            .is_some_and(|generation| self.push(Command::Information(generation)))
    }
    /// Session preferences apply to the next open; they never change the current item.
    pub fn set_preferences(&self, preferences: TrackPreferences) -> bool {
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        value.preferences = preferences;
        true
    }
    pub fn seek(&self, seconds: f64) -> bool {
        if !seconds.is_finite() || seconds < 0.0 {
            return false;
        }
        let Some(value) = self.snapshot() else {
            return false;
        };
        if value.state.phase != Phase::Ready || !value.state.seekable {
            return false;
        }
        let seconds = value
            .state
            .duration
            .map_or(seconds, |duration| seconds.min(duration));
        self.push(Command::Seek(value.state.generation, seconds))
    }
    fn push(&self, command: Command) -> bool {
        if self.shutdown.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut queue) = self.commands.try_lock() else {
            return false;
        };
        let mut settings_view = if matches!(&command, Command::Settings(_)) {
            let Ok(view) = self.snapshot.try_lock() else {
                return false;
            };
            Some(view)
        } else {
            None
        };
        match &command {
            Command::Seek(generation, _) => queue
                .items
                .retain(|item| !matches!(item,Command::Seek(other,_) if generation==other)),
            Command::Pause(generation, _) => queue
                .items
                .retain(|item| !matches!(item,Command::Pause(other,_) if generation==other)),
            Command::Track(generation, kind, _) => queue.items.retain(
                |item| !matches!(item, Command::Track(other, k, _) if generation == other && kind == k),
            ),
            Command::SubtitleDelay(generation, _) => queue.items.retain(
                |item| !matches!(item, Command::SubtitleDelay(other, _) if generation == other),
            ),
            Command::Settings(_) => queue
                .items
                .retain(|item| !matches!(item, Command::Settings(_))),
            Command::SubtitlePosition(_) => queue
                .items
                .retain(|item| !matches!(item, Command::SubtitlePosition(_))),
            Command::Picture(..)
            | Command::AudioDelay(..)
            | Command::Loop(..)
            | Command::Sound
            | Command::SubtitleStyle
            | Command::AudioDevice
            | Command::Visual
            | Command::RefreshDevices
            | Command::Information(_) => {
                let kind = std::mem::discriminant(&command);
                queue
                    .items
                    .retain(|item| std::mem::discriminant(item) != kind);
            }
            _ => {}
        }
        if queue.items.len() >= 128 {
            return false;
        }
        if let Command::Settings(settings) = &command
            && let Some(value) = settings_view.as_mut()
        {
            value.transport = *settings;
        }
        queue.items.push_back(command);
        drop(queue);
        self.wake();
        true
    }
    pub fn stop(&self) {
        // These locks protect bounded pure Rust state only, never native/I/O work. Stop must
        // invalidate old events and clear intents atomically before its independent wake latch.
        if let Ok(mut queue) = self.commands.lock() {
            queue.items.clear();
            if let Ok(mut value) = self.snapshot.lock() {
                value.state.stop();
                value.error = None;
                value.has_video = false;
                value.title.clear();
                value.artist.clear();
                value.tracks.clear();
                value.subtitle_delay = 0.0;
                value.resumed = None;
                value.frame_counters = None;
                value.av_offset = None;
                clear_item(&mut value);
            }
        }
        self.stop_playback.store(true, Ordering::Release);
        self.wake();
    }
    pub fn retry(&self) -> bool {
        if self.shutdown.load(Ordering::Acquire) {
            return false;
        }
        self.retry.store(true, Ordering::Release);
        self.wake();
        true
    }
    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::Release);
        self.wake();
    }
    /// A snapshot may still be on its way to disk. Closing waits for it, but not for long.
    pub fn writes_snapshot(&self) -> bool {
        self.snapshots.load(Ordering::Acquire) > 0
    }
    pub fn is_stopping(&self) -> bool {
        self.shutdown.load(Ordering::Acquire)
    }
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}
impl Drop for EngineWorker {
    fn drop(&mut self) {
        self.request_shutdown();
        self.events.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("engine_worker_panicked");
        }
    }
}
/// Forget everything that belongs to one opened file.
fn clear_item(value: &mut PlaybackSnapshot) {
    value.chapters.clear();
    value.audio_delay = 0.0;
    value.loop_points = LoopPoints::default();
    value.picture = Picture::default();
    value.engine_picture = Default::default();
    value.information = None;
    value.backdrop = Backdrop::None;
    value.missing_art = None;
    value.file_sound = FileSound::default();
    value.engine_values.clear();
}

fn set_graph(generation: Generation, visual: Visual, id: i64) -> Action {
    let mut action = Action::new(generation, &["set", GRAPH, &visual.graph(id)]);
    action.message = Some(VISUAL_FAILED);
    action
}
/// A graph cannot carry encoded sound, so passthrough ends before one is attached.
fn decoded_sound(generation: Generation) -> Action {
    Action::new(generation, &["set", "audio-spdif", ""])
}
fn playing_audio(engine: &Backend) -> Option<i64> {
    engine
        .number(c"current-tracks/audio/id")
        .map(|id| id as i64)
}
fn add_artwork(generation: Generation, path: &str, show: bool) -> Action {
    let flag = if show { "select" } else { "auto" };
    Action::new(generation, &["video-add", path, flag, "", "", "yes"]).tracks(ARTWORK_FAILED)
}
fn artwork_track(tracks: &[Track]) -> Option<i64> {
    tracks
        .iter()
        .find(|track| track.kind == TrackKind::Video && track.info.artwork)
        .map(|track| track.id)
}
/// Whether the file shows a real video, and what fills the picture area otherwise.
fn read_picture(engine: &Backend, visual: bool) -> (bool, Backdrop) {
    if engine.number(c"video-params/w").is_none() {
        (false, Backdrop::None)
    } else if visual {
        (false, Backdrop::Visual)
    } else if engine.flag(c"current-tracks/video/albumart") {
        (false, Backdrop::Artwork)
    } else {
        (true, Backdrop::None)
    }
}

const REDRAW_DELAY: Duration = Duration::from_millis(80);
const PASSTHROUGH_WAIT: Duration = Duration::from_secs(2);
const SOUND_PROPERTIES: [&str; 3] = ["audio-spdif", "af", "pitch"];
/// Engine values for the sound the snapshot asks for. `graph` tells that sound runs through a
/// graph, which stays attached after visuals are switched off, until the next file.
fn wanted_sound(value: &PlaybackSnapshot, graph: bool) -> [(&'static str, String); 3] {
    let codec = value
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Audio && track.selected)
        .and_then(|track| track.info.codec.as_deref());
    effects::engine_sound(
        &value.sound,
        value.file_sound,
        value.transport.speed,
        codec,
        value.passthrough_refused || graph,
    )
}
/// Commands for the sound values the engine does not have yet.
fn sound_actions(value: &PlaybackSnapshot, applied: &HashMap<String, String>) -> Vec<Action> {
    let graph = applied.get(GRAPH).is_some_and(|graph| !graph.is_empty())
        || (value.visual != Visual::Off && !value.has_video);
    wanted_sound(value, graph)
        .into_iter()
        .filter(|(name, wanted)| applied.get(*name) != Some(wanted))
        .map(|(name, wanted)| Action::new(value.state.generation, &["set", name, &wanted]))
        .collect()
}

/// The engine value of a saved subtitle style property; `None` for other properties.
fn style_property(style: &SubtitleStyle, name: &str) -> Option<String> {
    Some(match name {
        "sub-scale" => style.scale.to_string(),
        "sub-font" => style.font.clone().unwrap_or_else(|| "sans-serif".into()),
        "sub-color" => style.engine_color().to_owned(),
        "sub-codepage" => style.encoding.to_owned(),
        _ => return None,
    })
}

/// A new PNG path in `directory`, created if needed: "name 0-01-23.png", then "… (2).png".
fn snapshot_path(
    directory: &std::path::Path,
    media: Option<&std::path::Path>,
    position: Option<f64>,
) -> Option<(String, String)> {
    std::fs::create_dir_all(directory).ok()?;
    let stem: String = media
        .and_then(|path| path.file_stem())
        .map(|stem| stem.to_string_lossy().chars().take(120).collect())
        .unwrap_or_else(|| "Snapshot".into());
    let seconds = position.unwrap_or(0.0).max(0.0) as u64;
    let time = format!(
        "{}-{:02}-{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    (1..1000)
        .map(|n| match n {
            1 => format!("{} {time}.png", stem.trim_end()),
            n => format!("{} {time} ({n}).png", stem.trim_end()),
        })
        .map(|name| (directory.join(&name), name))
        .find(|(path, _)| !path.exists())
        .and_then(|(path, name)| Some((native_path_text(&path).ok()?, name)))
}

fn local_path(path: &std::path::Path) -> Result<String, String> {
    let path = std::fs::canonicalize(path).map_err(|_| {
        "This file could not be opened. Check that it exists and is readable.".to_owned()
    })?;
    if !path.is_file() {
        return Err("Open an individual audio or video file.".into());
    }
    if path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            ["m3u", "m3u8", "pls"]
                .iter()
                .any(|item| extension.eq_ignore_ascii_case(item))
        })
    {
        return Err(
            "This is a playlist file. Import M3U or M3U8 playlists with File > Import playlist."
                .into(),
        );
    }
    native_path_text(&path)
}

fn native_path_text(path: &std::path::Path) -> Result<String, String> {
    let value = path.to_str().ok_or(
        "This filename cannot be represented by the playback engine. Choose another file.",
    )?;
    if value.contains('\0') {
        return Err("This filename contains an unsupported NUL character.".into());
    }
    Ok(value.to_owned())
}

/// Validate an explicit subtitle path on the worker: an existing, recognized local file.
fn subtitle_path(path: &std::path::Path) -> Result<String, String> {
    let path = std::fs::canonicalize(path).map_err(|_| SUBTITLE_FAILED.to_owned())?;
    if !path.is_file() || !tracks::is_subtitle_path(&path) {
        return Err("Choose an SRT, ASS/SSA or WebVTT subtitle file.".into());
    }
    native_path_text(&path)
}

/// Menu name for a subtitle file. Without one the engine drops the part it shares with the video,
/// which can leave only "srt".
fn file_title(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A discovered same-basename subtitle, attached after its own generation loads.
struct Sidecar {
    path: String,
    /// Display-only file name; identity remains the native path above.
    title: String,
    language: Option<String>,
}

/// Bounded same-directory discovery. Never recursive; unreadable directories find nothing.
fn sidecars(media: &std::path::Path, explicit: &[String]) -> (Vec<Sidecar>, bool) {
    let Some(directory) = media.parent() else {
        return (Vec::new(), false);
    };
    let Ok(entries) = std::fs::read_dir(directory) else {
        return (Vec::new(), false);
    };
    let listing = entries
        .take(tracks::SIDECAR_SCAN_LIMIT + 1)
        .filter_map(|entry| entry.ok().map(|entry| entry.path()));
    let found = tracks::discover(media, listing);
    let sidecars = found
        .sidecars
        .iter()
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let native = native_path_text(path).ok()?;
            (!explicit.contains(&native)).then(|| Sidecar {
                title: file_title(&native),
                path: native,
                language: tracks::sidecar_language(media, path).flatten(),
            })
        })
        .collect();
    (sidecars, found.truncated)
}

/// Subtitles found online for this video earlier.
fn downloaded(media: &std::path::Path, folder: &std::path::Path) -> Vec<Sidecar> {
    if !found_subtitles::any(folder) {
        return Vec::new();
    }
    let Ok(Some(print)) = found_subtitles::fingerprint(media) else {
        return Vec::new();
    };
    found_subtitles::find(folder, &print)
        .into_iter()
        .take(tracks::MAX_SIDECARS)
        .filter_map(|(path, language)| {
            Some(Sidecar {
                path: native_path_text(&path).ok()?,
                title: "OpenSubtitles".into(),
                language,
            })
        })
        .collect()
}

const MAX_CHAPTERS: usize = 1000;
fn read_chapters(engine: &Backend) -> Vec<Chapter> {
    let count = engine
        .number(c"chapter-list/count")
        .map_or(0, |count| (count.max(0.0) as usize).min(MAX_CHAPTERS));
    let property = |index: usize, name: &str| {
        CString::new(format!("chapter-list/{index}/{name}")).expect("ASCII property name")
    };
    (0..count)
        .filter_map(|index| {
            Some(Chapter {
                start: engine.number(&property(index, "time"))?.max(0.0),
                title: engine
                    .text(&property(index, "title"))
                    // The engine invents "(unnamed)" for chapters without a title.
                    .filter(|title| !title.trim().is_empty() && title != "(unnamed)"),
            })
        })
        .collect()
}

const MAX_DEVICES: usize = 64;
/// Output devices the engine can open, with the automatic choice first.
fn read_devices(engine: &Backend) -> Vec<AudioDevice> {
    let count = engine
        .number(c"audio-device-list/count")
        .map_or(0, |count| (count.max(0.0) as usize).min(MAX_DEVICES));
    let property = |index: usize, name: &str| {
        CString::new(format!("audio-device-list/{index}/{name}")).expect("ASCII property name")
    };
    (0..count)
        .filter_map(|index| {
            let name = engine.text(&property(index, "name"))?;
            let description = engine
                .text(&property(index, "description"))
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| name.clone());
            Some(AudioDevice { name, description })
        })
        .collect()
}
fn available_device(engine: &Backend, wanted: &str) -> String {
    if !matches!(wanted, "" | "auto") && read_devices(engine).iter().any(|d| d.name == wanted) {
        wanted.to_owned()
    } else {
        "auto".to_owned()
    }
}

/// Describe the open file for the media information panel. Missing values are left out.
fn read_information(engine: &Backend) -> Vec<InfoSection> {
    let mut sections = Vec::new();
    let mut add = |heading: &str, rows: Vec<(&str, Option<String>)>| {
        let rows: Vec<_> = rows
            .into_iter()
            .filter_map(|(label, value)| Some((label.to_owned(), value.filter(|v| !v.is_empty())?)))
            .collect();
        if !rows.is_empty() {
            sections.push(InfoSection {
                heading: heading.to_owned(),
                rows,
            });
        }
    };
    let bitrate = |name| {
        engine
            .number(name)
            .filter(|bits| *bits >= 1.0)
            .map(|bits| format!("{:.0} kb/s", bits / 1000.0))
    };
    add(
        tr("File"),
        vec![
            (tr("Format"), engine.text(c"file-format")),
            (
                tr("Size"),
                engine
                    .number(c"file-size")
                    .map(|bytes| format!("{:.1} MB", bytes / 1_000_000.0)),
            ),
            (
                tr("Duration"),
                engine
                    .number(c"duration")
                    .map(|seconds| crate::interaction::timestamp(Some(seconds))),
            ),
        ],
    );
    let displayed = || {
        let (width, height) = decoded_size(engine)?;
        let side = |shown, visible: u32, whole| {
            Some(engine.number(shown)? * f64::from(visible) / engine.number(whole)?.max(1.0))
        };
        Some(format!(
            "{:.0} × {:.0}",
            side(c"video-params/dw", width, c"video-dec-params/w")?,
            side(c"video-params/dh", height, c"video-dec-params/h")?
        ))
    };
    if engine.number(c"video-dec-params/w").is_some() {
        add(
            tr("Video"),
            vec![
                (tr("Codec"), engine.text(c"video-codec")),
                (
                    tr("Resolution"),
                    decoded_size(engine).map(|(w, h)| format!("{w} × {h}")),
                ),
                (tr("Displayed as"), displayed()),
                (
                    tr("Frame rate"),
                    engine
                        .number(c"container-fps")
                        .map(|fps| format!("{} fps", (fps * 1000.0).round() / 1000.0)),
                ),
                (tr("Bit rate"), bitrate(c"video-bitrate")),
                (tr("Pixel format"), engine.text(c"video-params/pixelformat")),
                (tr("Color"), engine.text(c"video-params/colormatrix")),
                (tr("Transfer"), engine.text(c"video-params/gamma")),
                (
                    tr("Decoding"),
                    engine.text(c"hwdec-current").map(|name| {
                        if name == "no" {
                            tr("Software").into()
                        } else {
                            tr!("Hardware ({})", name)
                        }
                    }),
                ),
            ],
        );
    }
    add(
        tr("Audio"),
        vec![
            (tr("Codec"), engine.text(c"audio-codec")),
            (
                tr("Sample rate"),
                engine
                    .number(c"audio-params/samplerate")
                    .map(|rate| format!("{rate:.0} Hz")),
            ),
            (tr("Channels"), engine.text(c"audio-params/channels")),
            (tr("Bit rate"), bitrate(c"audio-bitrate")),
        ],
    );
    let count = engine
        .number(c"metadata/list/count")
        .map_or(0, |count| (count.max(0.0) as usize).min(64));
    let tag = |index: usize, part: &str| {
        engine.text(&CString::new(format!("metadata/list/{index}/{part}")).expect("ASCII name"))
    };
    let tags: Vec<_> = (0..count)
        .filter_map(|index| Some((tag(index, "key")?, tag(index, "value")?)))
        .map(|(key, value)| (key, value.chars().take(500).collect::<String>()))
        .collect();
    add(
        tr("Tags"),
        tags.iter()
            .map(|(key, value)| (key.as_str(), Some(value.clone())))
            .collect(),
    );
    sections
}

/// The engine's own values of everything in `PROPERTY_DEFAULTS`, for verification records.
fn read_values(engine: &Backend) -> Vec<(&'static str, String)> {
    PROPERTY_DEFAULTS
        .iter()
        .map(|(name, _)| *name)
        .chain(["estimated-vf-fps", "audio-params/format", "hwdec-current"])
        .filter_map(|name| Some((name, engine.text(&CString::new(name).ok()?)?)))
        .collect()
}

/// Read the engine's track list on the worker. Property names are built from bounded indices.
fn read_tracks(engine: &Backend) -> Vec<Track> {
    let count = engine
        .number(c"track-list/count")
        .map_or(0, |count| (count.max(0.0) as usize).min(tracks::MAX_TRACKS));
    let property = |index: usize, name: &str| {
        CString::new(format!("track-list/{index}/{name}")).expect("ASCII property name")
    };
    let mut result = Vec::with_capacity(count);
    for index in 0..count {
        let Some(kind) = engine
            .text(&property(index, "type"))
            .and_then(|kind| TrackKind::parse(&kind))
        else {
            continue;
        };
        let Some(id) = engine.number(&property(index, "id")) else {
            continue;
        };
        let text = |name| {
            engine
                .text(&property(index, name))
                .filter(|value| !value.is_empty())
        };
        result.push(Track {
            id: id as i64,
            kind,
            info: TrackInfo {
                title: text("title"),
                language: text("lang"),
                codec: text("codec"),
                default: engine.flag(&property(index, "default")),
                forced: engine.flag(&property(index, "forced")),
                external: engine.flag(&property(index, "external")),
                artwork: engine.flag(&property(index, "albumart")),
            },
            selected: engine.flag(&property(index, "selected")),
            ordinal: 0,
        });
    }
    tracks::assign_ordinals(&mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn isolated_worker() -> EngineWorker {
        EngineWorker {
            commands: Arc::new(Mutex::new(Queue {
                items: VecDeque::new(),
            })),
            snapshot: Arc::new(Mutex::new(PlaybackSnapshot::default())),
            events: None,
            shutdown: Arc::new(AtomicBool::new(false)),
            stop_playback: Arc::new(AtomicBool::new(false)),
            retry: Arc::new(AtomicBool::new(false)),
            snapshots: Arc::new(AtomicUsize::new(0)),
            thread: None,
        }
    }

    #[test]
    fn an_open_waits_briefly_for_the_busy_engine_thread() {
        let worker = isolated_worker();
        let request = || OpenRequest {
            path: "A.mp4".into(),
            ..OpenRequest::default()
        };
        let held = worker.snapshot.lock().unwrap();
        // Held for long: refused without a change, so the caller can try again.
        assert!(worker.open_item(request()).is_none());
        assert!(worker.commands.lock().unwrap().items.is_empty());
        drop(held);
        // Held for a moment: the open waits for it.
        let snapshot = worker.snapshot.clone();
        let (locked, wait) = mpsc::channel();
        let busy = thread::spawn(move || {
            let _held = snapshot.lock().unwrap();
            locked.send(()).unwrap();
            thread::sleep(Duration::from_millis(1));
        });
        wait.recv().unwrap();
        assert!(worker.open_item(request()).is_some());
        busy.join().unwrap();
        assert_eq!(worker.commands.lock().unwrap().items.len(), 1);
    }

    #[test]
    fn closing_waits_for_every_unwritten_snapshot() {
        let worker = isolated_worker();
        // Nothing is open, so there is no picture to save.
        assert!(!worker.snapshot_picture("Pictures".into()));
        assert!(!worker.writes_snapshot());
        {
            let mut value = worker.snapshot.lock().unwrap();
            let generation = value.state.open("A.mp4".into()).unwrap();
            value.state.apply(
                generation,
                PlaybackEvent::Loaded {
                    duration: Some(60.0),
                    seekable: true,
                },
            );
            value.has_video = true;
        }
        assert!(worker.snapshot_picture("Pictures".into()));
        assert!(worker.snapshot_picture("Pictures".into()));
        settle(&worker.snapshots);
        assert!(worker.writes_snapshot());
        settle(&worker.snapshots);
        assert!(!worker.writes_snapshot());
        // An unexpected extra reply does not wrap around.
        settle(&worker.snapshots);
        assert!(!worker.writes_snapshot());
        // A refused request is not waited for.
        worker.request_shutdown();
        assert!(!worker.snapshot_picture("Pictures".into()));
        assert!(!worker.writes_snapshot());
    }

    #[test]
    fn replacing_a_queued_open_is_atomic_even_when_snapshot_is_busy() {
        let worker = isolated_worker();
        assert!(worker.open("A.mp4".into(), false));
        assert!(worker.open("B.mp4".into(), true));
        let busy = worker.snapshot.lock().unwrap();
        assert!(!worker.open("C.mp4".into(), false));
        let queue = worker.commands.lock().unwrap();
        assert_eq!(queue.items.len(), 1);
        assert!(
            matches!(queue.items.front(),Some(Command::Open{path,software:true,..}) if path==std::path::Path::new("B.mp4"))
        );
        drop(queue);
        drop(busy);
        assert_eq!(worker.snapshot().unwrap().state.media, Some("B.mp4".into()));
    }

    #[test]
    fn settings_coalesce_atomically_and_survive_open_and_stop() {
        let worker = isolated_worker();
        let mut settings = TransportSettings::default();
        for volume in 0..=150 {
            settings.volume = volume as f64;
            assert!(worker.set_transport(settings));
        }
        assert_eq!(worker.commands.lock().unwrap().items.len(), 1);
        let busy = worker.snapshot.lock().unwrap();
        assert!(!worker.set_transport(TransportSettings::default()));
        assert!(
            matches!(worker.commands.lock().unwrap().items.front(), Some(Command::Settings(value)) if value.volume == 150.0)
        );
        drop(busy);
        assert!(worker.open("video.mp4".into(), false));
        assert_eq!(worker.snapshot().unwrap().transport, settings);
        worker.stop();
        assert_eq!(worker.snapshot().unwrap().transport, settings);
        settings.speed = f64::NAN;
        assert!(!worker.set_transport(settings));
        assert!(worker.commands.lock().unwrap().items.is_empty());
    }

    #[test]
    fn repeated_seeks_are_coalesced_and_stop_survives_a_full_queue() {
        let worker = isolated_worker();
        let generation = {
            let mut value = worker.snapshot.lock().unwrap();
            let generation = value.state.open("video.mp4".into()).unwrap();
            value.state.apply(
                generation,
                PlaybackEvent::Loaded {
                    duration: Some(3000.0),
                    seekable: true,
                },
            );
            generation
        };
        for seconds in 0..2000 {
            assert!(worker.seek(seconds as f64));
        }
        {
            let mut queue = worker.commands.lock().unwrap();
            assert_eq!(queue.items.len(), 1);
            assert!(
                matches!(queue.items.front(),Some(Command::Seek(_,seconds)) if *seconds==1999.0)
            );
            queue.items.clear();
            for _ in 0..128 {
                queue.items.push_back(Command::Pause(generation, false));
            }
        }
        worker.stop();
        assert!(worker.stop_playback.load(Ordering::Acquire));
        assert!(worker.commands.lock().unwrap().items.is_empty());
        let mut snapshot = worker.snapshot.lock().unwrap();
        assert_eq!(snapshot.state.phase, Phase::Empty);
        assert!(!snapshot.state.apply(
            generation,
            PlaybackEvent::Progress {
                position: 50.0,
                paused: false
            }
        ));
    }

    fn loaded_with_tracks(worker: &EngineWorker) -> Generation {
        let mut value = worker.snapshot.lock().unwrap();
        let generation = value.state.open("video.mkv".into()).unwrap();
        value.state.apply(
            generation,
            PlaybackEvent::Loaded {
                duration: Some(60.0),
                seekable: true,
            },
        );
        value.tracks = [
            (1, TrackKind::Audio),
            (2, TrackKind::Audio),
            (5, TrackKind::Subtitle),
        ]
        .into_iter()
        .map(|(id, kind)| Track {
            id,
            kind,
            info: TrackInfo::default(),
            selected: id == 1,
            ordinal: 0,
        })
        .collect();
        generation
    }

    #[test]
    fn track_selection_requires_an_observed_id_of_the_same_kind() {
        let worker = isolated_worker();
        assert!(
            !worker.select_track(TrackKind::Audio, Some(1)),
            "nothing loaded"
        );
        let generation = loaded_with_tracks(&worker);
        assert!(
            !worker.select_track(TrackKind::Audio, Some(5)),
            "subtitle ID as audio"
        );
        assert!(
            !worker.select_track(TrackKind::Subtitle, Some(2)),
            "audio ID as subtitle"
        );
        assert!(
            !worker.select_track(TrackKind::Audio, None),
            "audio cannot be turned off"
        );
        assert!(!worker.select_track(TrackKind::Video, Some(1)));
        assert!(
            !worker.select_track(TrackKind::Subtitle, Some(99)),
            "unknown ID"
        );
        assert!(worker.commands.lock().unwrap().items.is_empty());
        assert!(worker.select_track(TrackKind::Audio, Some(2)));
        assert!(worker.select_track(TrackKind::Audio, Some(1)));
        assert!(worker.select_track(TrackKind::Subtitle, Some(5)));
        assert!(worker.select_track(TrackKind::Subtitle, None));
        let queue = worker.commands.lock().unwrap();
        assert_eq!(queue.items.len(), 2, "latest choice per kind is kept");
        assert!(matches!(
            queue.items.front(),
            Some(Command::Track(g, TrackKind::Audio, Some(1))) if *g == generation
        ));
        assert!(matches!(
            queue.items.back(),
            Some(Command::Track(_, TrackKind::Subtitle, None))
        ));
    }

    #[test]
    fn subtitle_delay_coalesces_clamps_and_resets_on_open_and_stop() {
        let worker = isolated_worker();
        assert!(!worker.set_subtitle_delay(0.5), "nothing loaded");
        loaded_with_tracks(&worker);
        for step in 1..=1000 {
            assert!(worker.set_subtitle_delay(step as f64 * 0.1));
        }
        assert!(!worker.set_subtitle_delay(f64::NAN));
        {
            let queue = worker.commands.lock().unwrap();
            assert_eq!(queue.items.len(), 1);
            assert!(
                matches!(queue.items.front(), Some(Command::SubtitleDelay(_, value)) if *value == 60.0)
            );
        }
        worker.snapshot.lock().unwrap().subtitle_delay = 3.0;
        assert!(worker.open("next.mkv".into(), false));
        let value = worker.snapshot().unwrap();
        assert_eq!(value.subtitle_delay, 0.0);
        assert!(
            value.tracks.is_empty(),
            "tracks never carry over to another item"
        );
        worker.stop();
        assert!(worker.snapshot().unwrap().tracks.is_empty());
    }

    #[test]
    fn subtitles_attach_only_to_a_loaded_item_and_preferences_persist_for_the_session() {
        let worker = isolated_worker();
        assert!(!worker.add_subtitle("movie.srt".into()));
        let generation = loaded_with_tracks(&worker);
        assert!(worker.add_subtitle("movie.srt".into()));
        let preferences = TrackPreferences {
            audio_languages: vec!["ja".into()],
            subtitle_languages: vec!["en".into()],
            subtitle_mode: SubtitleMode::Always,
        };
        assert!(worker.set_preferences(preferences.clone()));
        assert!(worker.open_with_subtitles("next.mkv".into(), false, vec!["next.srt".into()]));
        let queue = worker.commands.lock().unwrap();
        assert!(
            queue
                .items
                .iter()
                .any(|command| matches!(command, Command::AddSubtitle(g, _) if *g == generation)),
            "stale generation is rejected later by the worker, not attached to the new item"
        );
        assert!(queue.items.iter().any(|command| matches!(
            command,
            Command::Open { subtitles, .. } if subtitles == &[PathBuf::from("next.srt")]
        )));
        drop(queue);
        assert_eq!(worker.snapshot().unwrap().preferences, preferences);
        worker.stop();
        assert_eq!(worker.snapshot().unwrap().preferences, preferences);
    }

    #[test]
    fn open_item_returns_its_generation_and_carries_resume_and_pause_intent() {
        let worker = isolated_worker();
        let stored = Stored {
            position_ms: 30_000,
            duration_ms: 600_000,
            size: 1,
            modified_ms: 2,
        };
        let first = worker
            .open_item(OpenRequest {
                path: "a.mkv".into(),
                start: Some(stored),
                paused: true,
                ..OpenRequest::default()
            })
            .unwrap();
        worker.snapshot.lock().unwrap().resumed = Some((first, 30.0));
        let second = worker
            .open_item(OpenRequest {
                path: "b.mkv".into(),
                ..OpenRequest::default()
            })
            .unwrap();
        assert_ne!(first, second);
        assert_eq!(
            worker.snapshot().unwrap().resumed,
            None,
            "a resume message never carries over to another item"
        );
        let queue = worker.commands.lock().unwrap();
        assert!(
            matches!(
                queue.items.as_slices().0,
                [Command::Open { generation, start: None, paused: false, .. }] if *generation == second
            ),
            "the superseded open and its resume point are dropped"
        );
    }

    #[test]
    fn native_path_conversion_preserves_unicode_and_rejects_nul() {
        let path = std::path::Path::new("C:/Media/हिन्दी 空間 😀.mp4");
        assert_eq!(
            native_path_text(path).unwrap(),
            "C:/Media/हिन्दी 空間 😀.mp4"
        );
        assert!(native_path_text(std::path::Path::new("bad\0name.mp4")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn unpaired_windows_surrogates_are_rejected_without_lossy_replacement() {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let units = [
            b'C' as u16,
            b':' as u16,
            b'\\' as u16,
            0xd800,
            b'.' as u16,
            b'm' as u16,
            b'p' as u16,
            b'4' as u16,
        ];
        let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
        assert!(native_path_text(&path).is_err());
        assert_eq!(path.as_os_str().encode_wide().collect::<Vec<_>>(), units);
    }

    #[test]
    fn playlist_files_are_refused_with_import_guidance() {
        let directory =
            std::env::temp_dir().join(format!("mediaplayer-playlist-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        for name in ["list.m3u8", "LIST.PLS"] {
            let path = directory.join(name);
            std::fs::write(
                &path, "#EXTM3U
",
            )
            .unwrap();
            let error = local_path(&path).unwrap_err();
            assert!(error.contains("Import playlist"), "{error}");
        }
        let media = directory.join("clip.mp4");
        std::fs::write(&media, b"").unwrap();
        assert!(local_path(&media).is_ok());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn shutdown_is_not_lost_with_pending_retries() {
        let runtime = std::env::temp_dir().join(format!(
            "mediaplayer-missing-runtime-{}",
            std::process::id()
        ));
        let worker = EngineWorker::start(runtime, None, || {}, || {}).unwrap();
        let _ = worker.retry();
        let _ = worker.retry();
        worker.request_shutdown();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !worker.is_finished() && Instant::now() < deadline {
            while worker.try_status().is_some() {}
            thread::sleep(Duration::from_millis(5));
        }
        assert!(worker.is_finished());
    }
}
