//! Desktop geometry and the screen's idle timer. No handles are retained.

/// Usable area (`[left, top, right, bottom]`, physical pixels, excluding the taskbar) of the
/// monitor nearest to the given physical-pixel point. `None` when Windows cannot report it.
#[cfg(windows)]
pub fn work_area_near(x: i32, y: i32) -> Option<[i32; 4]> {
    use windows_sys::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    };
    // SAFETY: MonitorFromPoint takes a point by value and, with MONITOR_DEFAULTTONEAREST, always
    // returns a monitor handle owned by the system; nothing is freed or retained.
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return None;
    }
    let empty = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: empty,
        rcWork: empty,
        dwFlags: 0,
    };
    // SAFETY: `info` is a properly sized, initialized MONITORINFO on this stack frame and lives
    // for the whole call; Windows writes only within it. The handle was just returned above.
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    if ok == 0 {
        return None;
    }
    let work = info.rcWork;
    Some([work.left, work.top, work.right, work.bottom])
}

#[cfg(not(windows))]
pub fn work_area_near(_x: i32, _y: i32) -> Option<[i32; 4]> {
    None
}

/// Make a window that is about to cover its monitor exactly one pixel taller.
///
/// Graphics drivers give an OpenGL window of exactly the monitor's size direct control of the
/// screen. Switching to that froze the picture for two seconds or more on Intel graphics. The
/// extra row is below the edge of the screen.
///
/// # Safety
/// `position` must be null or the `WINDOWPOS` of a `WM_WINDOWPOSCHANGING` message being handled for
/// `window` on the calling thread.
#[cfg(windows)]
pub(super) unsafe fn avoid_exact_cover(
    window: windows_sys::Win32::Foundation::HWND,
    position: *mut windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPOS,
) {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
        UI::WindowsAndMessaging::{GetWindowRect, SWP_NOMOVE, SWP_NOSIZE},
    };
    // SAFETY: The caller passes null or this message's live structure, which only this thread uses
    // until the message returns.
    let Some(position) = (unsafe { position.as_mut() }) else {
        return;
    };
    if position.flags & SWP_NOSIZE != 0 {
        return;
    }
    let mut target = RECT {
        left: position.x,
        top: position.y,
        right: 0,
        bottom: 0,
    };
    if position.flags & SWP_NOMOVE != 0 {
        // SAFETY: `window` is live while it handles a message; `target` is a live out-pointer.
        if unsafe { GetWindowRect(window, &mut target) } == 0 {
            return;
        }
    }
    target.right = target.left.saturating_add(position.cx);
    target.bottom = target.top.saturating_add(position.cy);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `target` is a live rectangle and `info` a properly sized structure on this stack.
    // The monitor handle is owned by the system.
    let known = unsafe {
        let monitor = MonitorFromRect(&target, MONITOR_DEFAULTTONULL);
        !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
    };
    let edges = |r: &RECT| [r.left, r.top, r.right, r.bottom];
    if known && edges(&target) == edges(&info.rcMonitor) {
        position.cy += 1;
    }
}

/// What must stay on while something plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Awake {
    /// Windows' own idle timers apply.
    #[default]
    Nothing,
    /// The computer, for sound.
    Computer,
    /// The computer and its screen, for video.
    Screen,
}

/// Hold off Windows' idle timers. The request belongs to the calling thread: Windows drops it when
/// the thread ends, and a later call from the same thread replaces it.
#[cfg(windows)]
pub fn keep_awake(awake: Awake) {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };
    let state = ES_CONTINUOUS
        | match awake {
            Awake::Nothing => 0,
            Awake::Computer => ES_SYSTEM_REQUIRED,
            Awake::Screen => ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        };
    // SAFETY: Takes flags by value and changes only this thread's own request.
    if unsafe { SetThreadExecutionState(state) } == 0 {
        tracing::warn!("keep_awake_failed");
    }
}
#[cfg(not(windows))]
pub fn keep_awake(_awake: Awake) {}

/// Identifier of the language Windows shows its own interface in.
#[cfg(windows)]
pub fn windows_language() -> u16 {
    // SAFETY: Takes no arguments and only reads the user's setting.
    unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }
}
#[cfg(not(windows))]
pub fn windows_language() -> u16 {
    0
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        System::Power::{
            ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        },
        UI::WindowsAndMessaging::{
            GetDesktopWindow, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SWP_NOSIZE, WINDOWPOS,
        },
    };

    #[test]
    fn each_request_replaces_the_last_and_can_be_withdrawn() {
        // SAFETY: Changes only this test thread's own request and returns the previous one.
        let previous = || unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        keep_awake(Awake::Screen);
        assert_eq!(
            previous(),
            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
        );
        keep_awake(Awake::Screen);
        keep_awake(Awake::Computer);
        assert_eq!(previous(), ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        keep_awake(Awake::Computer);
        keep_awake(Awake::Nothing);
        assert_eq!(previous(), ES_CONTINUOUS);
    }

    #[test]
    fn only_a_window_exactly_as_large_as_its_monitor_grows() {
        // SAFETY: Read-only system queries.
        let (window, width, height) = unsafe {
            (
                GetDesktopWindow(),
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
            )
        };
        let grown = |x, y, cx, cy, flags| {
            let mut position = WINDOWPOS {
                x,
                y,
                cx,
                cy,
                flags,
                ..Default::default()
            };
            // SAFETY: A live structure on this stack and the always-present desktop window.
            unsafe { avoid_exact_cover(window, &mut position) };
            position.cy - cy
        };
        assert_eq!(grown(0, 0, width, height, 0), 1);
        assert_eq!(grown(0, 0, width, height + 1, 0), 0);
        assert_eq!(grown(-8, -8, width + 16, height - 24, 0), 0);
        assert_eq!(grown(0, 0, width, height - 40, 0), 0);
        assert_eq!(grown(0, 0, width, height, SWP_NOSIZE), 0);
        // SAFETY: A null position is ignored.
        unsafe { avoid_exact_cover(window, std::ptr::null_mut()) };
    }
}
