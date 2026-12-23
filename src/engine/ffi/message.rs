//! Text from the program outside its own window: startup errors and command-line answers.
//! Hushframe is a windowed program, so Windows gives it no console and starting it opens none.

/// Show `text` where the person can see it: in redirected output, in the terminal that started
/// the program, or in a message box. Only for text that ends the program.
#[cfg(windows)]
pub fn show_text(text: &str, error: bool) {
    use std::{io::Write, os::windows::io::AsRawHandle};
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType},
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
        },
    };
    let handle = if error {
        std::io::stderr().as_raw_handle()
    } else {
        std::io::stdout().as_raw_handle()
    };
    // SAFETY: GetFileType only queries the handle; a null or stale value makes it report "unknown".
    // The standard handle stays owned by the process and is neither closed nor kept here.
    let redirected = !handle.is_null() && unsafe { GetFileType(handle) } != FILE_TYPE_UNKNOWN;
    if redirected {
        // Nothing is left to tell when the receiving end has gone.
        if error {
            let _ = writeln!(std::io::stderr(), "{text}");
        } else {
            let _ = writeln!(std::io::stdout(), "{text}");
        }
        return;
    }
    // SAFETY: Takes a constant and no pointers. The program ends right after this text, so sharing
    // the terminal's Ctrl+C and close events never reaches a player window.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0
        && let Ok(mut console) = std::fs::OpenOptions::new().write(true).open("CONOUT$")
        && writeln!(console, "\r\n{}", text.replace('\n', "\r\n")).is_ok()
    {
        return;
    }
    let wide = |text: &str| -> Vec<u16> {
        text.chars()
            .filter(|c| *c != '\0')
            .collect::<String>()
            .encode_utf16()
            .chain(Some(0))
            .collect()
    };
    let (body, title) = (wide(text), wide("Hushframe"));
    let icon = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY: Both strings are NUL-terminated and outlive this blocking call. There is no owner
    // window: this runs before the app window exists or after it has been destroyed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_SETFOREGROUND | icon,
        )
    };
}

#[cfg(not(windows))]
pub fn show_text(text: &str, error: bool) {
    if error {
        eprintln!("{text}");
    } else {
        println!("{text}");
    }
}
