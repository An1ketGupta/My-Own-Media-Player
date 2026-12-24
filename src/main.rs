#![deny(unsafe_code)]
// A windowed program: Windows opens no console beside the player.
#![windows_subsystem = "windows"]

mod app;
mod host;
mod ui;

use std::{
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, Mutex, OnceLock},
};

use media_player::{
    diagnostics, engine,
    online::Access,
    persistence::Locations,
    platform::{self, AppPaths},
    preferences,
};

#[derive(Default)]
struct Options {
    runtime: Option<PathBuf>,
    check_engine: bool,
    help: bool,
    files: Vec<PathBuf>,
    software: bool,
    verify: Option<PathBuf>,
    close_after_ms: Option<u64>,
    interface: Option<app::InterfaceProbe>,
    data_dir: Option<PathBuf>,
    online_port: Option<u16>,
}

fn options() -> Result<Options, String> {
    let mut result = Options::default();
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--runtime-dir" {
            result.runtime = Some(
                arguments
                    .next()
                    .ok_or("--runtime-dir requires an absolute directory")?
                    .into(),
            );
        } else if argument == "--verify-interface" {
            let path: PathBuf = arguments
                .next()
                .ok_or("--verify-interface requires a script JSON path")?
                .into();
            result.interface = Some(app::InterfaceProbe::read(&path).map_err(|e| e.to_string())?);
        } else if argument == "--data-dir" {
            let path: PathBuf = arguments
                .next()
                .ok_or("--data-dir requires an absolute directory")?
                .into();
            if !path.is_absolute() {
                return Err("--data-dir requires an absolute directory".into());
            }
            result.data_dir = Some(path);
        } else if argument == "--online-test-server" {
            result.online_port = Some(
                arguments
                    .next()
                    .and_then(|value| value.to_str()?.parse().ok())
                    .filter(|port| *port != 0)
                    .ok_or("--online-test-server requires a port number")?,
            );
        } else if argument == "--check-engine" {
            result.check_engine = true;
        } else if argument == "--software" {
            result.software = true;
        } else if argument == "--verify-session" {
            result.verify = Some(
                arguments
                    .next()
                    .ok_or("--verify-session requires an output JSON path")?
                    .into(),
            );
        } else if argument == "--verify-close-after-ms" {
            result.close_after_ms = Some(
                arguments
                    .next()
                    .and_then(|value| value.into_string().ok())
                    .ok_or("Expected a millisecond duration")?
                    .parse()
                    .map_err(|_| "Invalid millisecond duration")?,
            );
        } else if argument == "--help" || argument == "-h" {
            result.help = true;
        } else {
            if argument.to_string_lossy().starts_with('-') {
                return Err("Unrecognized option. Use --help.".into());
            }
            result.files.push(argument.into());
        }
    }
    if result.interface.is_some() && result.verify.is_some() {
        return Err("Choose one verification mode per process.".into());
    }
    if result.close_after_ms.is_some() && result.verify.is_none() {
        return Err("--verify-close-after-ms requires --verify-session".into());
    }
    if result.online_port.is_some() && result.interface.is_none() {
        return Err("--online-test-server requires --verify-interface".into());
    }
    Ok(result)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            engine::show_text(&error.to_string(), true);
            ExitCode::FAILURE
        }
    }
}

/// Receive files from later launches; each request repaints the window once it exists.
fn start_server(
    name: &str,
    window: &Arc<OnceLock<egui::Context>>,
) -> Option<engine::InstanceServer> {
    let window = window.clone();
    engine::InstanceServer::start(name.to_owned(), move || {
        if let Some(window) = window.get() {
            window.request_repaint();
        }
    })
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = options().map_err(std::io::Error::other)?;
    if options.help {
        engine::show_text(
            &format!(
                "Velour {}\n\nUsage: velour [--runtime-dir ABSOLUTE_DIRECTORY] [--software] [--data-dir ABSOLUTE_DIRECTORY] [FILE...]\n\nSeveral files form the queue and the first one plays. One .m3u/.m3u8 file is imported as the queue. A folder adds the media files inside it. If a Velour window is already open, files open there unless that is turned off in Settings.\n--check-engine Verify native initialization without a window.\n--software Use software decoding for this run; default Auto.\n--data-dir Keep settings, history and playlists in this directory instead of the per-user locations.\n--verify-session OUTPUT.json Run the developer pause/seek/resize/replace/stop exercise with the supplied files.\n--verify-interface SCRIPT.json Run explicit developer interface captures/input checks.\n--online-test-server PORT With --verify-interface, send online lookups to this port on this computer instead of the internet.",
                env!("CARGO_PKG_VERSION")
            ),
            false,
        );
        return Ok(());
    }
    let runtime = platform::runtime_directory(options.runtime.as_deref())?;
    // Only an ordinary start moves data saved under the app's earlier name.
    let ordinary = options.data_dir.is_none()
        && options.verify.is_none()
        && options.interface.is_none()
        && !options.check_engine;
    let paths = AppPaths::resolve(ordinary);
    // Developer verification never touches the person's saved state unless a directory is given.
    let locations = match (&options.data_dir, &paths) {
        (Some(dir), _) => Locations {
            database: Some(dir.join("player.sqlite3")),
            preferences: Some(dir.join("settings.toml")),
        },
        _ if options.verify.is_some() || options.interface.is_some() => Locations::default(),
        (None, Ok(paths)) => Locations {
            database: Some(paths.database.clone()),
            preferences: Some(paths.preferences.clone()),
        },
        (None, Err(_)) => Locations::default(),
    };
    // Developer verification uses the shared window and snapshot folder only with its own data.
    let isolated = options.verify.is_some() || options.interface.is_some();
    let snapshots = match &options.data_dir {
        Some(dir) => Some(dir.join("Snapshots")),
        None if isolated => None,
        None => platform::snapshot_directory(),
    };
    // Developer verification reaches no online service, only a server it runs itself.
    let access = (!isolated || options.online_port.is_some()).then_some(Access {
        local_port: options.online_port,
    });
    let window = Arc::new(OnceLock::new());
    let server = match &locations.database {
        Some(database) if !options.check_engine => {
            let name = engine::instance_name(database);
            let reuse = !options.files.is_empty()
                && !options.software
                && !isolated
                && locations
                    .preferences
                    .as_deref()
                    .and_then(|path| preferences::load(path).ok())
                    .is_none_or(|loaded| loaded.preferences.single_window);
            if reuse && engine::send_to_instance(&name, &options.files) {
                return Ok(());
            }
            let server = start_server(&name, &window);
            // Several launches at once: another one became the open window in the meantime.
            if server.is_none() && reuse && engine::send_to_instance(&name, &options.files) {
                return Ok(());
            }
            server
        }
        _ => None,
    };
    let (log_guard, log_warning) = match &paths {
        Ok(paths) => match diagnostics::start(&paths.logs) {
            Ok(guard) => (Some(guard), None),
            Err(_) => (None, Some("Local diagnostics could not be saved. Playback can continue.".to_owned())),
        },
        Err(_) => (None, Some("Your application-data directories could not be located. Local diagnostics are unavailable.".to_owned())),
    };
    let log_guard = Arc::new(Mutex::new(log_guard));
    tracing::info!(
        app_version = env!("CARGO_PKG_VERSION"),
        milestone = "M5",
        "application_start"
    );
    let result = if options.check_engine {
        match engine::check_engine(&runtime) {
            Ok(info) => {
                engine::show_text(
                    &format!(
                        "Engine initialized and destroyed successfully.\n{}\nClient API {}.{}\nPlayback and rendering were not exercised.",
                        info.version, info.api_major, info.api_minor
                    ),
                    false,
                );
                Ok(())
            }
            Err(error) => {
                tracing::warn!(category = error.category(), "engine_check_failed");
                Err(Box::new(error) as Box<dyn std::error::Error>)
            }
        }
    } else {
        let host = host::Host::new()?;
        let ready = window.clone();
        let started = app::Started::begin(
            runtime.clone(),
            locations.clone(),
            options.files.first().cloned(),
            move || {
                if let Some(window) = ready.get() {
                    window.request_repaint();
                }
            },
            host.frame_signal(),
        )?;
        let guard = log_guard.clone();
        let finish = Box::new(move || {
            end_log(&guard);
            engine::end_process();
        });
        let viewport = egui::ViewportBuilder::default()
            .with_title("Velour")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size(app::MIN_WINDOW_SIZE)
            // The app draws its own window buttons and resize edges.
            .with_decorations(false);
        host.run(viewport, move |created| {
            let _ = window.set(created.ctx.clone());
            Ok(app::FoundationApp::new(
                created,
                runtime,
                paths.ok(),
                log_warning,
                options.files,
                options.software,
                options.verify,
                options.close_after_ms,
                options.interface,
                locations,
                server,
                snapshots,
                access,
                started,
                finish,
            )?)
        })
        .map_err(|error| {
            tracing::warn!("window_start_failed");
            Box::new(std::io::Error::other(format!(
                "Velour could not open its window. Start it again; if this keeps happening, update the graphics driver.
Details: {error}"
            ))) as Box<dyn std::error::Error>
        })
    };
    end_log(&log_guard);
    result
}

/// Write the last log lines and close the log.
fn end_log(guard: &Mutex<Option<diagnostics::DiagnosticsGuard>>) {
    if let Some(guard) = guard.lock().ok().and_then(|mut guard| guard.take()) {
        tracing::info!(
            dropped_log_records = guard.dropped_records(),
            "application_exit"
        );
    }
}
