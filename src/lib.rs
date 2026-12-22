//! Windows local playback, lifecycle and transport contracts. Persistence is planned for M4.
#![deny(unsafe_code)]

pub mod adjust;
pub mod artwork;
pub mod controller;
pub mod diagnostics;
pub mod effects;
pub mod found_subtitles;
pub mod i18n;
pub mod interaction;
// All native loading, pointers and unsafe operations are confined to this adapter.
#[allow(unsafe_code)]
pub mod engine;
pub mod media_files;
pub mod online;
pub mod opensubtitles;
pub mod persistence;
pub mod platform;
pub mod playlist;
pub mod preferences;
pub mod queue;
pub mod resume;
pub mod shortcuts;
pub mod storage;
pub mod tracks;
