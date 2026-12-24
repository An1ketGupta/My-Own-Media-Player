//! Ending the program once everything is saved.

/// End the process at once, without unloading the engine or the graphics driver.
///
/// Windows reclaims memory, threads, sound and graphics by itself. Doing it step by step first
/// keeps a closed window's process around for about another third of a second. Nothing may be
/// left to save: no destructor runs after this.
#[cfg(windows)]
pub fn end_process() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    // SAFETY: GetCurrentProcess returns a constant pseudo handle that needs no closing, and it
    // always allows ending the process itself. No library's exit code runs, so no engine or driver
    // thread can meet half-released state.
    unsafe { TerminateProcess(GetCurrentProcess(), 0) };
}
#[cfg(not(windows))]
pub fn end_process() {}
