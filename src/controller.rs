//! Engine-independent load lifecycle for M1. Native events must be assigned the serialized
//! adapter generation before reaching this reducer; libmpv does not supply our generation.
use std::path::PathBuf;

/// Accumulate repeated relative intents before the native position catches up.
pub fn seek_target(
    pending: Option<f64>,
    confirmed: Option<f64>,
    delta: f64,
    duration: Option<f64>,
) -> Option<f64> {
    if !delta.is_finite() {
        return None;
    }
    let base = pending
        .or(confirmed)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(0.0);
    let target = (base + delta).max(0.0);
    if !target.is_finite() {
        return None;
    }
    Some(
        duration
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map_or(target, |duration| target.min(duration)),
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Generation(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Phase {
    Empty,
    Loading,
    Ready,
    Ended,
    Failed,
    ShuttingDown,
}

#[derive(Clone, Debug)]
pub struct PlaybackState {
    pub generation: Generation,
    pub phase: Phase,
    pub media: Option<PathBuf>,
    pub paused: bool,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    pub seekable: bool,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            generation: Generation(0),
            phase: Phase::Empty,
            media: None,
            paused: true,
            position: None,
            duration: None,
            seekable: false,
        }
    }
}

pub enum PlaybackEvent {
    Loaded {
        duration: Option<f64>,
        seekable: bool,
    },
    Progress {
        position: f64,
        paused: bool,
    },
    PauseObserved {
        paused: bool,
    },
    Ended,
    Failed,
}

impl PlaybackState {
    /// Reject opens during shutdown or exhausted generation space without changing current state.
    pub fn open(&mut self, path: PathBuf) -> Option<Generation> {
        if self.phase == Phase::ShuttingDown {
            return None;
        }
        let generation = Generation(self.generation.0.checked_add(1)?);
        *self = Self {
            generation,
            phase: Phase::Loading,
            media: Some(path),
            ..Self::default()
        };
        Some(generation)
    }

    /// True only when a current, legal event changed the state.
    pub fn apply(&mut self, generation: Generation, event: PlaybackEvent) -> bool {
        if generation != self.generation || self.phase == Phase::ShuttingDown {
            return false;
        }
        match event {
            PlaybackEvent::Loaded { duration, seekable } if self.phase == Phase::Loading => {
                self.duration = duration.filter(|value| value.is_finite() && *value >= 0.0);
                self.seekable = seekable;
                self.phase = Phase::Ready;
            }
            PlaybackEvent::PauseObserved { paused } if self.phase == Phase::Ready => {
                self.paused = paused;
            }
            PlaybackEvent::Progress { position, paused }
                if self.phase == Phase::Ready && position.is_finite() && position >= 0.0 =>
            {
                self.position = Some(
                    self.duration
                        .map_or(position, |duration| position.min(duration)),
                );
                self.paused = paused;
            }
            PlaybackEvent::Ended if self.phase == Phase::Ready => {
                self.phase = Phase::Ended;
                self.paused = true;
            }
            PlaybackEvent::Failed if matches!(self.phase, Phase::Loading | Phase::Ready) => {
                self.phase = Phase::Failed;
                self.paused = true;
            }
            _ => return false,
        }
        true
    }

    /// Invalidates in-flight events even when no replacement file is requested.
    pub fn stop(&mut self) -> bool {
        if self.phase == Phase::ShuttingDown {
            return false;
        }
        let Some(next) = self.generation.0.checked_add(1) else {
            return false;
        };
        *self = Self {
            generation: Generation(next),
            ..Self::default()
        };
        true
    }

    pub fn shutdown(&mut self) {
        self.phase = Phase::ShuttingDown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpause_can_be_confirmed_before_position_and_rejects_replaced_generations() {
        let mut state = PlaybackState::default();
        let first = state.open("A.mp4".into()).unwrap();
        assert!(!state.apply(first, PlaybackEvent::PauseObserved { paused: false }));
        state.apply(
            first,
            PlaybackEvent::Loaded {
                duration: None,
                seekable: false,
            },
        );
        assert!(state.apply(first, PlaybackEvent::PauseObserved { paused: false }));
        assert_eq!(state.position, None);
        assert!(!state.paused);
        let second = state.open("B.mp4".into()).unwrap();
        state.apply(
            second,
            PlaybackEvent::Loaded {
                duration: None,
                seekable: false,
            },
        );
        assert!(!state.apply(first, PlaybackEvent::PauseObserved { paused: false }));
        assert!(state.paused);
    }

    #[test]
    fn keyboard_seek_repeats_accumulate_and_clamp() {
        let first = seek_target(None, Some(10.0), 5.0, Some(30.0));
        let second = seek_target(first, Some(10.0), 5.0, Some(30.0));
        assert_eq!(second, Some(20.0));
        assert_eq!(
            seek_target(second, Some(10.0), 30.0, Some(30.0)),
            Some(30.0)
        );
        assert_eq!(seek_target(second, None, -50.0, None), Some(0.0));
        assert!(seek_target(None, None, f64::NAN, None).is_none());
    }

    #[test]
    fn rapid_replace_ignores_obsolete_loads_and_progress() {
        let mut state = PlaybackState::default();
        let first = state.open("A.mp4".into()).unwrap();
        let second = state.open("B.mp4".into()).unwrap();
        let active = state.open("C.mp4".into()).unwrap();
        assert!(!state.apply(
            first,
            PlaybackEvent::Loaded {
                duration: Some(10.0),
                seekable: true
            }
        ));
        assert!(!state.apply(second, PlaybackEvent::Failed));
        assert!(state.apply(
            active,
            PlaybackEvent::Loaded {
                duration: Some(100.0),
                seekable: true
            }
        ));
        assert!(!state.apply(
            first,
            PlaybackEvent::Progress {
                position: 50.0,
                paused: false
            }
        ));
        assert_eq!(state.media, Some(PathBuf::from("C.mp4")));
        assert_eq!(state.position, None);
        assert_eq!(state.phase, Phase::Ready);
    }

    #[test]
    fn stop_and_shutdown_cannot_be_undone_by_late_events() {
        let mut state = PlaybackState::default();
        let generation = state.open("video.mp4".into()).unwrap();
        assert!(state.stop());
        assert!(!state.apply(generation, PlaybackEvent::Failed));
        assert_eq!(state.phase, Phase::Empty);
        let generation = state.open("audio.flac".into()).unwrap();
        state.shutdown();
        assert!(!state.apply(
            generation,
            PlaybackEvent::Loaded {
                duration: None,
                seekable: false
            }
        ));
        assert!(state.open("other.mp4".into()).is_none());
        assert!(!state.stop());
    }

    #[test]
    fn rejects_invalid_timestamps_and_preserves_unknown_duration() {
        let mut state = PlaybackState::default();
        let generation = state.open("video.mp4".into()).unwrap();
        assert!(!state.apply(
            generation,
            PlaybackEvent::Progress {
                position: 5.0,
                paused: false
            }
        ));
        assert!(state.apply(
            generation,
            PlaybackEvent::Loaded {
                duration: Some(f64::NAN),
                seekable: false
            }
        ));
        assert_eq!(state.duration, None);
        for position in [f64::NAN, f64::INFINITY, -1.0] {
            assert!(!state.apply(
                generation,
                PlaybackEvent::Progress {
                    position,
                    paused: false
                }
            ));
        }
        assert!(state.apply(
            generation,
            PlaybackEvent::Progress {
                position: 5.0,
                paused: true
            }
        ));
        assert_eq!(state.position, Some(5.0));
    }
}
