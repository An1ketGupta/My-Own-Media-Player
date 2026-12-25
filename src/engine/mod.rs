//! Safe M0 facade. Native objects are created, used and destroyed on the engine worker.
mod ffi;
mod runtime;
mod worker;

pub(crate) use ffi::credentials::{
    Credential, read as read_credential, remove as remove_credential, write as write_credential,
};
pub use ffi::dialog::{MediaPicker, PickerKind};
pub use ffi::display::{Awake, keep_awake, windows_language, work_area_near};
pub use ffi::exit::end_process;
pub use ffi::hotkeys::{GlobalHotkeys, HotkeyEvent};
pub use ffi::instance::{InstanceServer, instance_name, send_to_instance};
pub use ffi::layers::{Area, Layers, Picture, input_waits, run_due_timers};
pub use ffi::message::show_text;
pub use ffi::playback::{INTERRUPTED, VideoSurface};
pub use ffi::taskbar::{Taskbar, TaskbarState};
pub use ffi::thumbnails::{Thumbnail, Thumbnails};
pub use ffi::tray::{Tray, TrayEvent, TrayItem, TrayState};
pub(crate) use ffi::web::{WebError, WebRequest, open_page, send};
pub use runtime::{RuntimeManifest, VerifiedRuntime, verify_runtime};
pub use worker::{
    AudioDevice, Backdrop, EngineStatus, EngineWorker, FrameCounters, InfoSection, OpenRequest,
    PlaybackSnapshot,
};

use std::path::Path;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Playback failed: {0}")]
    Playback(String),
    #[error(
        "The playback components are missing. Reinstall Velour, or extract the complete download again, then retry."
    )]
    RuntimeMissing,
    #[error("The playback component record is invalid: {0}.")]
    InvalidManifest(&'static str),
    #[error("The playback components could not be read.")]
    RuntimeIo(#[source] std::io::Error),
    #[error(
        "A playback component failed its integrity check. Reinstall Velour, or extract the complete download again."
    )]
    Integrity,
    #[error("This preview's playback components require Windows x64.")]
    UnsupportedPlatform,
    #[error("A playback component could not be loaded. Check its architecture and required DLLs.")]
    Load(#[source] libloading::Error),
    #[error("The playback component does not provide a required function: {0}.")]
    MissingSymbol(&'static str),
    #[error(
        "The playback component API is incompatible (found {major}.{minor}; need 2.7 or newer within major 2)."
    )]
    IncompatibleApi { major: u64, minor: u64 },
    #[error("The playback engine could not allocate a new instance.")]
    Create,
    #[error("The playback engine rejected the {option} setting (code {code}).")]
    Option { option: &'static str, code: i32 },
    #[error("The playback engine could not start (code {0}).")]
    Initialize(i32),
    #[error("The playback worker could not start.")]
    WorkerStart(#[source] std::io::Error),
    #[error("The playback worker stopped unexpectedly.")]
    WorkerStopped,
}

impl EngineError {
    /// Stable, path-free category for normal logs.
    pub fn category(&self) -> &'static str {
        match self {
            Self::Playback(_) => "playback",
            Self::RuntimeMissing => "runtime_missing",
            Self::InvalidManifest(_) => "invalid_runtime_record",
            Self::RuntimeIo(_) => "runtime_io",
            Self::Integrity => "runtime_integrity",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::Load(_) => "native_load",
            Self::MissingSymbol(_) => "missing_symbol",
            Self::IncompatibleApi { .. } => "incompatible_api",
            Self::Create => "engine_create",
            Self::Option { .. } => "engine_option",
            Self::Initialize(_) => "engine_initialize",
            Self::WorkerStart(_) => "worker_start",
            Self::WorkerStopped => "worker_stopped",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EngineInfo {
    pub version: String,
    pub api_major: u64,
    pub api_minor: u64,
}

/// Headless check uses the identical verification and initialization path as the GUI.
/// The core is dropped on this calling thread before the function returns.
pub fn check_engine(directory: &Path) -> Result<EngineInfo, EngineError> {
    let runtime = verify_runtime(directory)?;
    let engine = ffi::Core::open(&runtime, None)?;
    Ok(engine.info().clone())
}
