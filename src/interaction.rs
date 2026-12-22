//! Pure transport validation and overlay timing, independent of native playback and widgets.
use std::time::Duration;

/// Above 100% the sound is amplified, which can distort loud recordings.
pub const MAX_VOLUME: f64 = 150.0;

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
            && (0.0..=MAX_VOLUME).contains(&self.volume)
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

/// Subtitle position (percent of the picture height, 100 = normal) that keeps subtitles just above
/// controls covering `covered` (0..1) of the bottom of the video area. Never above mid-picture.
pub fn subtitle_position(covered: Option<f32>) -> u8 {
    let Some(covered) = covered.filter(|c| c.is_finite() && *c > 0.0) else {
        return 100;
    };
    (100.0 - covered.min(1.0) * 100.0 - 2.0)
        .clamp(50.0, 100.0)
        .floor() as u8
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

/// Read a typed time: seconds, `m:ss` or `h:mm:ss`, with optional decimals on the seconds.
pub fn parse_timestamp(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').map(str::trim).collect();
    let (last, leading) = parts.split_last()?;
    if leading.len() > 2 {
        return None;
    }
    let digits = |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
    let (whole, fraction) = last.split_once('.').unwrap_or((last, "0"));
    if !digits(whole) || !digits(fraction) || !leading.iter().all(|part| digits(part)) {
        return None;
    }
    let seconds: f64 = last.parse().ok()?;
    let mut total = 0.0;
    for (index, part) in leading.iter().enumerate() {
        let value: f64 = part.parse().ok()?;
        // Only the first field may exceed 59, so 90:00 works but 1:75:00 is a typo.
        if index > 0 && value >= 60.0 {
            return None;
        }
        total = total * 60.0 + value;
    }
    if !leading.is_empty() && seconds >= 60.0 {
        return None;
    }
    Some(total * 60.0 + seconds)
}

/// An axis-aligned rectangle in one coordinate space: `[left, top, right, bottom]`.
pub type Bounds = [f32; 4];

/// How to move or shrink a window so all of it lies inside the usable desktop area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowFit {
    /// New top-left corner of the outer (decorated) window.
    pub position: [f32; 2],
    /// New content size, when the window is larger than the usable area.
    pub inner_size: Option<[f32; 2]>,
}

/// Fit `outer` (the decorated window) into `work` (the monitor without the taskbar). `inner` is the
/// current content size and `min_inner` the smallest allowed content size, all in one unit.
/// Returns `None` when the window already fits, so a correctly placed window is never touched.
pub fn fit_window(
    outer: Bounds,
    inner: [f32; 2],
    work: Bounds,
    min_inner: [f32; 2],
) -> Option<WindowFit> {
    const SLACK: f32 = 1.0;
    let valid = |b: Bounds| b.iter().all(|v| v.is_finite()) && b[2] > b[0] && b[3] > b[1];
    if !valid(outer) || !valid(work) || !inner.iter().all(|v| v.is_finite()) {
        return None;
    }
    if outer[0] >= work[0] - SLACK
        && outer[1] >= work[1] - SLACK
        && outer[2] <= work[2] + SLACK
        && outer[3] <= work[3] + SLACK
    {
        return None;
    }
    let (outer_w, outer_h) = (outer[2] - outer[0], outer[3] - outer[1]);
    let (work_w, work_h) = (work[2] - work[0], work[3] - work[1]);
    // Decorations (title bar and borders) keep their size when the content shrinks.
    let chrome = [(outer_w - inner[0]).max(0.0), (outer_h - inner[1]).max(0.0)];
    let fitted = [
        (work_w - chrome[0]).min(inner[0]).max(min_inner[0]),
        (work_h - chrome[1]).min(inner[1]).max(min_inner[1]),
    ];
    let inner_size = (fitted != inner).then_some(fitted);
    let (width, height) = (fitted[0] + chrome[0], fitted[1] + chrome[1]);
    // Prefer keeping the window where it is; otherwise slide it just inside the nearest edges.
    // A window that still cannot fit keeps its title bar on screen.
    let place = |start: f32, size: f32, low: f32, high: f32| {
        if size >= high - low {
            low
        } else {
            start.clamp(low, high - size)
        }
    };
    Some(WindowFit {
        position: [
            place(outer[0], width, work[0], work[2]),
            place(outer[1], height, work[1], work[3]),
        ],
        inner_size,
    })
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
        for volume in [f64::NAN, f64::INFINITY, -0.1, 150.1] {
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
    fn a_window_inside_the_work_area_is_left_alone() {
        let work = [0.0, 0.0, 1536.0, 824.0];
        assert_eq!(
            fit_window(
                [100.0, 50.0, 1210.0, 789.0],
                [1100.0, 700.0],
                work,
                [640.0, 400.0]
            ),
            None
        );
    }
    #[test]
    fn an_offscreen_window_slides_back_without_resizing() {
        // 125% on 1920x1080: 1536x824 usable points. The default position puts the bottom low.
        let work = [0.0, 0.0, 1536.0, 824.0];
        let fit = fit_window(
            [200.0, 150.0, 1310.0, 889.0],
            [1100.0, 700.0],
            work,
            [640.0, 400.0],
        )
        .unwrap();
        assert_eq!(fit.inner_size, None);
        assert_eq!(fit.position, [200.0, 85.0]);
    }
    #[test]
    fn a_window_larger_than_the_work_area_shrinks_and_keeps_its_title_bar_visible() {
        // 175% on 1920x1080: 1097x590 usable points.
        let work = [0.0, 0.0, 1097.0, 590.0];
        let fit = fit_window(
            [30.0, 20.0, 1140.0, 769.0],
            [1100.0, 729.0],
            work,
            [640.0, 400.0],
        )
        .unwrap();
        assert_eq!(fit.inner_size, Some([1087.0, 570.0]));
        assert_eq!(fit.position, [0.0, 0.0]);
        // Never below the minimum, even on a tiny work area; the top-left stays reachable.
        let tiny = fit_window(
            [-50.0, -40.0, 1060.0, 709.0],
            [1100.0, 700.0],
            [0.0, 0.0, 600.0, 380.0],
            [640.0, 400.0],
        )
        .unwrap();
        assert_eq!(tiny.inner_size, Some([640.0, 400.0]));
        assert_eq!(tiny.position, [0.0, 0.0]);
    }
    #[test]
    fn a_secondary_monitor_with_negative_coordinates_is_respected() {
        let work = [-1280.0, 0.0, 0.0, 984.0];
        let fit = fit_window(
            [-300.0, 10.0, 810.0, 749.0],
            [1100.0, 700.0],
            work,
            [640.0, 400.0],
        )
        .unwrap();
        assert_eq!(fit.position, [-1110.0, 10.0]);
        assert_eq!(fit.inner_size, None);
        assert_eq!(
            fit_window([f32::NAN, 0.0, 1.0, 1.0], [1.0, 1.0], work, [1.0, 1.0]),
            None
        );
    }
    #[test]
    fn subtitles_move_above_visible_controls_and_back() {
        assert_eq!(subtitle_position(None), 100);
        assert_eq!(subtitle_position(Some(0.0)), 100);
        assert_eq!(subtitle_position(Some(f32::NAN)), 100);
        // 120-point transport on a 600-point video area covers 20%.
        assert_eq!(subtitle_position(Some(0.2)), 78);
        // A tiny window never pushes subtitles above the middle.
        assert_eq!(subtitle_position(Some(0.9)), 50);
    }
    #[test]
    fn typed_times_accept_common_forms_and_reject_typos() {
        for (text, seconds) in [
            ("83", 83.0),
            (" 1:23 ", 83.0),
            ("90:00", 5400.0),
            ("1:02:03.5", 3723.5),
            ("0:00", 0.0),
        ] {
            assert_eq!(parse_timestamp(text), Some(seconds), "{text}");
        }
        for text in [
            "", ":", "1:", "1:75", "1:75:00", "-5", "1e9", "1:2:3:4", "abc", "1.2.3", "inf",
        ] {
            assert_eq!(parse_timestamp(text), None, "{text}");
        }
    }
    #[test]
    fn unknown_and_invalid_times_are_never_invented_durations() {
        assert_eq!(timestamp(None), "--:--");
        assert_eq!(timestamp(Some(f64::NAN)), "--:--");
        assert_eq!(timestamp(Some(-1.0)), "--:--");
        assert_eq!(timestamp(Some(3661.9)), "1:01:01");
    }
}
