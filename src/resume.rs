//! Resume eligibility, completion and application rules from the playback contract.
//! Pure functions over confirmed engine values; no storage or engine access.
use std::time::Duration;

pub const MIN_DURATION_MS: i64 = 120_000;
pub const MIN_POSITION_MS: i64 = 10_000;
pub const COMPLETE_REMAINING_MS: i64 = 30_000;
/// Completion fraction expressed in per-mille to avoid float comparisons at the boundary.
pub const COMPLETE_PER_MILLE: i64 = 950;
pub const CAPTURE_INTERVAL: Duration = Duration::from_secs(5);
pub const MESSAGE_TIME: Duration = Duration::from_secs(8);

/// Convert confirmed seconds to integer milliseconds; NaN, infinite and negative are rejected.
pub fn to_ms(seconds: Option<f64>) -> Option<i64> {
    let seconds = seconds?;
    if !seconds.is_finite() || seconds < 0.0 || seconds > (i64::MAX / 1000) as f64 {
        return None;
    }
    Some((seconds * 1000.0).round() as i64)
}

/// Confirmed facts about the active item at capture time.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub has_video: bool,
    pub seekable: bool,
    pub duration: Option<f64>,
    pub position: Option<f64>,
    /// Natural end of file was reached.
    pub ended: bool,
}

/// What persistence should do with a progress sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// Store this resume point.
    Save { position_ms: i64, duration_ms: i64 },
    /// Playback is complete: remove any earlier resume point.
    Clear,
    /// Not eligible and not complete: leave stored state unchanged.
    Ignore,
}

pub fn decide(sample: Sample) -> Decision {
    if !sample.has_video || !sample.seekable {
        return Decision::Ignore;
    }
    let Some(duration_ms) = to_ms(sample.duration) else {
        return Decision::Ignore;
    };
    if sample.ended {
        return if duration_ms >= MIN_DURATION_MS {
            Decision::Clear
        } else {
            Decision::Ignore
        };
    }
    if duration_ms < MIN_DURATION_MS {
        return Decision::Ignore;
    }
    let Some(position_ms) = to_ms(sample.position) else {
        return Decision::Ignore;
    };
    if is_complete(position_ms, duration_ms) {
        return Decision::Clear;
    }
    if position_ms < MIN_POSITION_MS {
        return Decision::Ignore;
    }
    Decision::Save {
        position_ms,
        duration_ms,
    }
}

pub fn is_complete(position_ms: i64, duration_ms: i64) -> bool {
    position_ms.saturating_mul(1000) >= duration_ms.saturating_mul(COMPLETE_PER_MILLE)
        || duration_ms.saturating_sub(position_ms) <= COMPLETE_REMAINING_MS
}

/// A stored resume point and the file identity recorded with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stored {
    pub position_ms: i64,
    pub duration_ms: i64,
    pub size: u64,
    pub modified_ms: i64,
}

/// Position to seek to after FILE_LOADED, or `None` to start at zero. A changed size or
/// modification time means uncertain content and never resumes.
pub fn apply(
    stored: Stored,
    size: u64,
    modified_ms: i64,
    loaded: Sample,
    user_sought: bool,
) -> Option<f64> {
    if user_sought || stored.size != size || stored.modified_ms != modified_ms {
        return None;
    }
    if !loaded.has_video || !loaded.seekable {
        return None;
    }
    let duration_ms = to_ms(loaded.duration)?;
    if duration_ms < MIN_DURATION_MS
        || stored.position_ms < MIN_POSITION_MS
        || stored.position_ms >= duration_ms
        || is_complete(stored.position_ms, duration_ms)
    {
        return None;
    }
    Some(stored.position_ms as f64 / 1000.0)
}

/// Periodic capture while playing; event captures (pause, stop, replace, close) are immediate.
pub fn periodic_due(since_last: Option<Duration>) -> bool {
    since_last.is_none_or(|elapsed| elapsed >= CAPTURE_INTERVAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(duration: f64, position: f64) -> Sample {
        Sample {
            has_video: true,
            seekable: true,
            duration: Some(duration),
            position: Some(position),
            ended: false,
        }
    }

    #[test]
    fn eligibility_boundaries_match_the_contract() {
        assert_eq!(decide(video(119.9, 50.0)), Decision::Ignore);
        assert_eq!(
            decide(video(120.0, 10.0)),
            Decision::Save {
                position_ms: 10_000,
                duration_ms: 120_000
            }
        );
        assert_eq!(decide(video(1000.0, 9.9)), Decision::Ignore);
        assert!(matches!(decide(video(1000.0, 10.0)), Decision::Save { .. }));
        // 95% threshold on a long item; 30 s remaining threshold on a shorter one.
        assert!(matches!(
            decide(video(1000.0, 949.9)),
            Decision::Save { .. }
        ));
        assert_eq!(decide(video(1000.0, 950.0)), Decision::Clear);
        assert!(matches!(decide(video(200.0, 169.9)), Decision::Save { .. }));
        assert_eq!(decide(video(200.0, 170.0)), Decision::Clear);
    }

    #[test]
    fn invalid_unknown_audio_and_unseekable_values_are_ignored() {
        for bad in [f64::NAN, f64::INFINITY, -1.0] {
            assert_eq!(decide(video(bad, 50.0)), Decision::Ignore);
            assert_eq!(decide(video(500.0, bad)), Decision::Ignore);
        }
        let mut sample = video(500.0, 50.0);
        sample.duration = None;
        assert_eq!(decide(sample), Decision::Ignore);
        let mut audio = video(500.0, 50.0);
        audio.has_video = false;
        assert_eq!(
            decide(audio),
            Decision::Ignore,
            "audio starts at zero this release"
        );
        let mut stream = video(500.0, 50.0);
        stream.seekable = false;
        assert_eq!(decide(stream), Decision::Ignore);
    }

    #[test]
    fn natural_end_clears_even_early_positions() {
        let mut ended = video(500.0, 3.0);
        ended.ended = true;
        assert_eq!(decide(ended), Decision::Clear);
        ended.duration = Some(60.0);
        assert_eq!(decide(ended), Decision::Ignore);
    }

    #[test]
    fn apply_rejects_changed_files_user_seeks_and_invalid_points() {
        let stored = Stored {
            position_ms: 754_000,
            duration_ms: 1_000_000,
            size: 42,
            modified_ms: 7,
        };
        let loaded = video(1000.0, 0.0);
        assert_eq!(apply(stored, 42, 7, loaded, false), Some(754.0));
        assert_eq!(apply(stored, 43, 7, loaded, false), None, "size changed");
        assert_eq!(
            apply(stored, 42, 8, loaded, false),
            None,
            "timestamp-only change"
        );
        assert_eq!(
            apply(stored, 42, 7, loaded, true),
            None,
            "user already sought"
        );
        assert_eq!(
            apply(stored, 42, 7, video(700.0, 0.0), false),
            None,
            "past new end"
        );
        let complete = Stored {
            position_ms: 990_000,
            ..stored
        };
        assert_eq!(apply(complete, 42, 7, loaded, false), None);
        let mut audio = loaded;
        audio.has_video = false;
        assert_eq!(apply(stored, 42, 7, audio, false), None);
    }

    #[test]
    fn conversions_and_capture_cadence() {
        assert_eq!(to_ms(Some(1.2345)), Some(1235));
        assert_eq!(to_ms(Some(f64::MAX)), None);
        assert_eq!(to_ms(None), None);
        assert!(periodic_due(None));
        assert!(!periodic_due(Some(Duration::from_millis(4999))));
        assert!(periodic_due(Some(CAPTURE_INTERVAL)));
    }
}
