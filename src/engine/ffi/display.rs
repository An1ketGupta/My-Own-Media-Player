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

/// Rows or columns left free where a hidden taskbar waits for the pointer.
const TASKBAR_EDGE: i32 = 2;

/// Area of a maximized window that would otherwise fill its whole monitor (`[left, top, right,
/// bottom]`). `hidden` tells at which of these edges a taskbar hides itself.
#[cfg_attr(not(windows), allow(dead_code))]
fn uncovered([left, top, right, bottom]: [i32; 4], hidden: [bool; 4]) -> [i32; 4] {
    if hidden == [false; 4] {
        // See `avoid_exact_cover`: the extra row is below the edge of the screen.
        return [left, top, right, bottom + 1];
    }
    let gap = hidden.map(|hidden| if hidden { TASKBAR_EDGE } else { 0 });
    [left + gap[0], top + gap[1], right - gap[2], bottom - gap[3]]
}

/// Correct the area that the window library chose for a maximized or fullscreen window without a
/// Windows frame. It leaves out the taskbar when a maximized window goes fullscreen and the top
/// row in any other fullscreen, and a maximized window covers the edge that brings a hidden taskbar
/// back.
///
/// # Safety
/// `chosen` must be the first rectangle of a `WM_NCCALCSIZE` message (with a nonzero `wparam`)
/// being handled for `window` on the calling thread, after the window library handled it, and
/// `proposed` the value it had before.
#[cfg(windows)]
pub(super) unsafe fn correct_frameless_area(
    window: windows_sys::Win32::Foundation::HWND,
    proposed: windows_sys::Win32::Foundation::RECT,
    chosen: *mut windows_sys::Win32::Foundation::RECT,
) {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect},
        UI::{
            Shell::{ABM_GETAUTOHIDEBAREX, APPBARDATA, SHAppBarMessage},
            WindowsAndMessaging::{GWL_STYLE, GetWindowLongW, IsZoomed, WS_CAPTION},
        },
    };
    // SAFETY: The caller passes this message's live structure, which only this thread uses until
    // the message returns.
    let Some(chosen) = (unsafe { chosen.as_mut() }) else {
        return;
    };
    // SAFETY: `window` is live while it handles a message; both calls only read its state.
    let (zoomed, style) = unsafe { (IsZoomed(window) != 0, GetWindowLongW(window, GWL_STYLE)) };
    if style as u32 & WS_CAPTION != WS_CAPTION {
        // The window library drops this style only for fullscreen, which covers everything.
        *chosen = proposed;
        return;
    }
    if !zoomed {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `proposed` is a live rectangle and `info` a properly sized structure on this stack.
    // The monitor handle is owned by the system.
    let known = unsafe {
        let monitor = MonitorFromRect(&proposed, MONITOR_DEFAULTTONULL);
        !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0
    };
    let edges = |r: &RECT| [r.left, r.top, r.right, r.bottom];
    if !known || edges(chosen) != edges(&info.rcMonitor) {
        return;
    }
    // ABE_LEFT, ABE_TOP, ABE_RIGHT and ABE_BOTTOM are 0 to 3, the order used here.
    let hidden = [0, 1, 2, 3].map(|edge| {
        let mut bar = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            uEdge: edge,
            rc: info.rcMonitor,
            ..Default::default()
        };
        // SAFETY: `bar` is a properly sized structure on this stack; the call only asks.
        unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0 }
    });
    let [left, top, right, bottom] = uncovered(edges(chosen), hidden);
    *chosen = RECT {
        left,
        top,
        right,
        bottom,
    };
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
    fn a_maximized_window_leaves_the_hidden_taskbar_reachable() {
        let screen = [0, 0, 1920, 1080];
        let bottom = [false, false, false, true];
        assert_eq!(uncovered(screen, bottom), [0, 0, 1920, 1078]);
        let left = [true, false, false, false];
        assert_eq!(uncovered([-1920, 0, 0, 1080], left), [-1918, 0, 0, 1080]);
        assert_eq!(uncovered(screen, [false; 4]), [0, 0, 1920, 1081]);
    }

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
