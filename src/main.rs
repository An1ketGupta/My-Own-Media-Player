#![deny(unsafe_code)]

mod app;
mod ui;

use std::{path::PathBuf, process::ExitCode};

use media_player::{
    diagnostics, engine,
    platform::{self, AppPaths},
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
    if result.files.len() > 1 && result.verify.is_none() {
        return Err(
            "Open one startup file at a time. Multiple files will be supported with the queue."
                .into(),
        );
    }
    Ok(result)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = options().map_err(std::io::Error::other)?;
    if options.help {
        println!(
            "MediaPlayer\n\nUsage: media-player [--runtime-dir ABSOLUTE_DIRECTORY] [--software] [FILE]\n\n--check-engine Verify native initialization without a window.\n--software Use software decoding; default Auto.\n--verify-session OUTPUT.json Run the developer pause/seek/resize/replace/stop exercise with the supplied files.\n--verify-interface SCRIPT.json Run explicit developer interface captures/input checks."
        );
        return Ok(());
    }
    let runtime = platform::runtime_directory(options.runtime.as_deref())?;
    let paths = AppPaths::resolve();
    let (log_guard, log_warning) = match &paths {
        Ok(paths) => match diagnostics::start(&paths.logs) {
            Ok(guard) => (Some(guard), None),
            Err(_) => (None, Some("Local diagnostics could not be saved. Playback can continue.".to_owned())),
        },
        Err(_) => (None, Some("Your application-data directories could not be located. Local diagnostics are unavailable.".to_owned())),
    };
    tracing::info!(
        app_version = env!("CARGO_PKG_VERSION"),
        milestone = "M2",
        "application_start"
    );
    let result = if options.check_engine {
        match engine::check_engine(&runtime) {
            Ok(info) => {
                println!(
                    "Engine initialized and destroyed successfully.\n{}\nClient API {}.{}\nPlayback and rendering were not exercised.",
                    info.version, info.api_major, info.api_minor
                );
                Ok(())
            }
            Err(error) => {
                tracing::warn!(category = error.category(), "engine_check_failed");
                Err(Box::new(error) as Box<dyn std::error::Error>)
            }
        }
    } else {
        let native = eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: eframe::egui::ViewportBuilder::default()
                .with_title("MediaPlayer")
                .with_inner_size([1100.0, 700.0])
                .with_min_inner_size([640.0, 400.0])
                .with_clamp_size_to_monitor_size(true),
            ..Default::default()
        };
        eframe::run_native(
            "MediaPlayer",
            native,
            Box::new(move |context| {
                if context.gl.is_none() {
                    return Err(std::io::Error::other(
                        "The OpenGL window could not be initialized.",
                    )
                    .into());
                }
                Ok(Box::new(app::FoundationApp::new(
                    context,
                    runtime,
                    paths.ok(),
                    log_warning,
                    options.files,
                    options.software,
                    options.verify,
                    options.close_after_ms,
                    options.interface,
                )?))
            }),
        )
        .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)
    };
    if let Some(guard) = &log_guard {
        tracing::info!(
            dropped_log_records = guard.dropped_records(),
            "application_exit"
        );
    }
    drop(log_guard);
    result
}
