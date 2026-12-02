use super::{EngineError, EngineInfo, VideoSurface, ffi::playback::Backend, verify_runtime};
use crate::{
    controller::{Generation, Phase, PlaybackEvent, PlaybackState},
    interaction::TransportSettings,
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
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
    Stopped,
}
#[derive(Clone, Debug, Default)]
pub struct PlaybackSnapshot {
    pub state: PlaybackState,
    pub has_video: bool,
    pub decoder: String,
    pub audio_output: String,
    pub error: Option<String>,
    pub loads: u64,
    pub transport: TransportSettings,
    pub confirmed_transport: TransportSettings,
    pub title: String,
    pub artist: String,
}
enum Command {
    Open {
        generation: Generation,
        path: PathBuf,
        software: bool,
    },
    Pause(Generation, bool),
    Seek(Generation, f64),
    Settings(TransportSettings),
}
struct Action {
    generation: Generation,
    args: Vec<String>,
    load: bool,
    fatal: bool,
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
    thread: Option<JoinHandle<()>>,
}
impl EngineWorker {
    pub fn start(
        directory: PathBuf,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, EngineError> {
        let commands = Arc::new(Mutex::new(Queue {
            items: VecDeque::new(),
        }));
        let snapshot = Arc::new(Mutex::new(PlaybackSnapshot::default()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop_playback = Arc::new(AtomicBool::new(false));
        let retry = Arc::new(AtomicBool::new(true));
        let (sender, events) = mpsc::sync_channel(128);
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
        let queue = commands.clone();
        let view = snapshot.clone();
        let closing = shutdown.clone();
        let stop = stop_playback.clone();
        let again = retry.clone();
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
                        Backend::open(&runtime, closing.clone(), notify.clone())
                    }) {
                        Ok(value) => {
                            let info = value.info();
                            let surface = value.surface.clone();
                            backend = Some(value);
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
                    actions.clear();
                    loading = None;
                    let _ = engine.command(u64::MAX - 1, &["stop".into()]);
                }
                while let Some(event) = engine.event() {
                    match event.id {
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
                                && event.error < 0
                            {
                                if action.load {
                                    loading = None
                                }
                                let message =
                                    format!("Playback command failed (code {}).", event.error);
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
                                let has_video = engine.number(c"video-params/w").is_some();
                                let decoder =
                                    engine.text(c"hwdec-current").unwrap_or_else(|| "no".into());
                                let title = engine.text(c"media-title").unwrap_or_default();
                                let artist =
                                    engine.text(c"metadata/by-key/artist").unwrap_or_default();
                                if let Ok(mut value) = view.lock()
                                    && value.state.apply(
                                        generation,
                                        PlaybackEvent::Loaded { duration, seekable },
                                    )
                                {
                                    value.has_video = has_video;
                                    value.decoder = decoder;
                                    value.loads += 1;
                                    value.title = title;
                                    value.artist = artist;
                                    actions.push_front(Action {
                                        generation,
                                        args: vec!["set".into(), "pause".into(), "no".into()],
                                        load: false,
                                        fatal: false,
                                    });
                                    tracing::info!("media_loaded");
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
                                match event.reason{
                                    Some(0)=>{if let Ok(mut value)=view.lock(){value.state.apply(generation,PlaybackEvent::Ended);}notify();}
                                    Some(4)=>fail(generation,"This file could not be played. Open another file or retry.".into()),
                                    _=>{}
                                }
                            }
                        }
                        24 => {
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
                // Admit one intent only when previous async commands have replied. File loads
                // themselves are serialized through FILE_LOADED/END_FILE, not reply timing alone.
                if in_flight.is_none() && actions.is_empty() {
                    let command = if let Ok(mut commands) = queue.lock() {
                        if matches!(commands.items.front(), Some(Command::Open { .. }))
                            && (loading.is_some() || !engine.surface.ready())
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
                            } => match local_path(&path) {
                                Ok(path) => {
                                    let settings =
                                        view.lock().map(|v| v.transport).unwrap_or_default();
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
                                        vec!["loadfile".into(), path, "replace".into()],
                                    ] {
                                        let load = args[0] == "loadfile";
                                        actions.push_back(Action {
                                            generation,
                                            args,
                                            load,
                                            fatal: true,
                                        });
                                    }
                                }
                                Err(message) => {
                                    let _ = engine.command(u64::MAX - 1, &["stop".into()]);
                                    fail(generation, message);
                                }
                            },
                            Command::Pause(generation, paused) => actions.push_back(Action {
                                generation,
                                args: vec![
                                    "set".into(),
                                    "pause".into(),
                                    if paused { "yes".into() } else { "no".into() },
                                ],
                                load: false,
                                fatal: false,
                            }),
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
                                        actions.push_back(Action {
                                            generation,
                                            args: vec!["set".into(), name.into(), value],
                                            load: false,
                                            fatal: false,
                                        });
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
                                    actions.push_back(Action {
                                        generation,
                                        args: vec![
                                            "seek".into(),
                                            seconds.to_string(),
                                            "absolute+exact".into(),
                                        ],
                                        load: false,
                                        fatal: false,
                                    });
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
                let playing = view
                    .lock()
                    .is_ok_and(|value| value.state.phase == Phase::Ready && !value.state.paused);
                if progress.elapsed() >= Duration::from_millis(250)
                    || (!playing && in_flight.is_none())
                {
                    if let Some(generation) = native_generation {
                        let ready = view.lock().is_ok_and(|value| {
                            value.state.phase == Phase::Ready
                                && value.state.generation == generation
                        });
                        if ready {
                            let position = engine.number(c"time-pos");
                            let paused = engine.flag(c"pause");
                            let decoder =
                                engine.text(c"hwdec-current").unwrap_or_else(|| "no".into());
                            let has_video = engine.number(c"video-params/w").is_some();
                            let audio_output = engine.text(c"current-ao").unwrap_or_default();
                            let confirmed_transport = TransportSettings {
                                volume: engine.number(c"volume").unwrap_or(70.0),
                                muted: engine.flag(c"mute"),
                                speed: engine.number(c"speed").unwrap_or(1.0),
                            };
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
                                value.audio_output = audio_output;
                                value.confirmed_transport = confirmed_transport;
                            }
                            notify();
                        }
                    }
                    progress = Instant::now();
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
        if self.shutdown.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut queue) = self.commands.try_lock() else {
            return false;
        };
        if queue
            .items
            .iter()
            .filter(|command| !matches!(command, Command::Open { .. }))
            .count()
            >= 128
        {
            return false;
        }
        let Ok(mut value) = self.snapshot.try_lock() else {
            return false;
        };
        let Some(generation) = value.state.open(path.clone()) else {
            return false;
        };
        queue
            .items
            .retain(|command| !matches!(command, Command::Open { .. }));
        value.error = None;
        value.has_video = false;
        value.decoder.clear();
        value.audio_output.clear();
        value.title.clear();
        value.artist.clear();
        queue.items.push_back(Command::Open {
            generation,
            path,
            software,
        });
        drop(value);
        drop(queue);
        self.wake();
        true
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
            Command::Settings(_) => queue
                .items
                .retain(|item| !matches!(item, Command::Settings(_))),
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
        return Err("This prototype opens individual audio and video files. Playlist import is not available yet.".into());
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
            thread: None,
        }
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
        for volume in 0..=100 {
            settings.volume = volume as f64;
            assert!(worker.set_transport(settings));
        }
        assert_eq!(worker.commands.lock().unwrap().items.len(), 1);
        let busy = worker.snapshot.lock().unwrap();
        assert!(!worker.set_transport(TransportSettings::default()));
        assert!(
            matches!(worker.commands.lock().unwrap().items.front(), Some(Command::Settings(value)) if value.volume == 100.0)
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
    fn shutdown_is_not_lost_with_pending_retries() {
        let runtime = std::env::temp_dir().join(format!(
            "mediaplayer-missing-runtime-{}",
            std::process::id()
        ));
        let worker = EngineWorker::start(runtime, || {}).unwrap();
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
