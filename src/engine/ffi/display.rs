//! Desktop geometry from Windows. Read-only queries; no handles are retained.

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
