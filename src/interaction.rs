//! Pure transport validation and overlay timing, independent of native playback and widgets.
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportSettings {
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
}
impl Default for TransportSettings {
    fn default() -> Self {
        Self {
            volume: 70.0,
            muted: false,
            speed: 1.0,
        }
    }
}
impl TransportSettings {
    pub fn valid(self) -> bool {
        self.volume.is_finite()
            && (0.0..=100.0).contains(&self.volume)
            && self.speed.is_finite()
            && (0.25..=4.0).contains(&self.speed)
    }
}

pub const HIDE_AFTER: Duration = Duration::from_millis(2500);
pub const FADE_TIME: Duration = Duration::from_millis(150);

/// Return opacity and the next required timer. Hidden and pinned controls have no timer.
pub fn overlay(elapsed: Duration, pinned: bool, reduced_motion: bool) -> (f32, Option<Duration>) {
    if pinned {
        return (1.0, None);
    }
    if elapsed < HIDE_AFTER {
        return (1.0, Some(HIDE_AFTER - elapsed));
    }
    let fading = elapsed - HIDE_AFTER;
    if reduced_motion || fading >= FADE_TIME {
        return (0.0, None);
    }
    (
        1.0 - fading.as_secs_f32() / FADE_TIME.as_secs_f32(),
        Some(Duration::from_millis(16)),
    )
}

pub fn timestamp(seconds: Option<f64>) -> String {
    let Some(seconds) = seconds.filter(|v| v.is_finite() && *v >= 0.0) else {
        return "--:--".into();
    };
    let seconds = seconds.min(u32::MAX as f64) as u32;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hiding_is_bounded_and_pinned_controls_do_not_schedule_idle_frames() {
        assert_eq!(
            overlay(Duration::ZERO, false, false),
            (1.0, Some(HIDE_AFTER))
        );
        let (opacity, next) = overlay(HIDE_AFTER + FADE_TIME / 2, false, false);
        assert!((opacity - 0.5).abs() < 0.01 && next.is_some());
        assert_eq!(overlay(HIDE_AFTER + FADE_TIME, false, false), (0.0, None));
        assert_eq!(overlay(HIDE_AFTER, false, true), (0.0, None));
        assert_eq!(overlay(Duration::from_secs(100), true, false), (1.0, None));
    }
    #[test]
    fn transport_rejects_nonfinite_and_out_of_range_values() {
        for volume in [f64::NAN, f64::INFINITY, -0.1, 100.1] {
            assert!(
                !TransportSettings {
                    volume,
                    ..Default::default()
                }
                .valid()
            );
        }
        for speed in [f64::NAN, 0.0, 0.249, 4.001] {
            assert!(
                !TransportSettings {
                    speed,
                    ..Default::default()
                }
                .valid()
            );
        }
        assert!(
            TransportSettings {
                volume: 0.0,
                speed: 4.0,
                muted: true
            }
            .valid()
        );
    }
    #[test]
    fn unknown_and_invalid_times_are_never_invented_durations() {
        assert_eq!(timestamp(None), "--:--");
        assert_eq!(timestamp(Some(f64::NAN)), "--:--");
        assert_eq!(timestamp(Some(-1.0)), "--:--");
        assert_eq!(timestamp(Some(3661.9)), "1:01:01");
    }
}
