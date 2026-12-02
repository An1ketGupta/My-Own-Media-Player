//! Windows dialog calls share the audited native boundary. No engine/core is used here.
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::thread::{self, JoinHandle};

type Selection = Result<Option<PathBuf>, String>;

/// Which file types the picker offers. Both return one local path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerKind {
    Media,
    Subtitle,
}

/// One owned dialog thread. Closing the application cancels its dialog and joins this owner.
pub struct MediaPicker {
    kind: PickerKind,
    receiver: Receiver<Selection>,
    thread: Option<JoinHandle<()>>,
    native_thread: Arc<AtomicU32>,
}
impl MediaPicker {
    pub fn start(
        kind: PickerKind,
        notify: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let native_thread = Arc::new(AtomicU32::new(0));
        let id = native_thread.clone();
        let thread = thread::Builder::new()
            .name("file-picker".into())
            .spawn(move || {
                #[cfg(windows)]
                // SAFETY: No pointers or ownership transfer; identifies only this dedicated thread.
                id.store(
                    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() },
                    Ordering::Release,
                );
                #[cfg(not(windows))]
                let _ = id;
                let _ = sender.send(choose(kind));
                notify();
            })?;
        Ok(Self {
            kind,
            receiver,
            thread: Some(thread),
            native_thread,
        })
    }
    pub fn kind(&self) -> PickerKind {
        self.kind
    }
    pub fn try_recv(&self) -> Result<Selection, TryRecvError> {
        self.receiver.try_recv()
    }
}
impl Drop for MediaPicker {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            while !thread.is_finished() {
                cancel_dialog(self.native_thread.load(Ordering::Acquire));
                thread::sleep(std::time::Duration::from_millis(10));
            }
            if thread.join().is_err() {
                tracing::warn!("file_picker_thread_failed");
            }
        }
    }
}

#[cfg(windows)]
fn cancel_dialog(thread_id: u32) {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumThreadWindows, PostMessageW, WM_CLOSE},
    };
    unsafe extern "system" fn close(window: HWND, _: LPARAM) -> i32 {
        // SAFETY: EnumThreadWindows supplies a live top-level window belonging solely to our
        // dedicated dialog thread. Posting WM_CLOSE transfers no memory and never waits on it.
        unsafe {
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
        1
    }
    if thread_id != 0 {
        // SAFETY: Dedicated owned thread ID, no borrowed callback data. The callback returns
        // normally and only posts cancellation; enumeration retains no callback after return.
        unsafe {
            EnumThreadWindows(thread_id, Some(close), 0);
        }
    }
}
#[cfg(not(windows))]
fn cancel_dialog(_: u32) {}

#[cfg(windows)]
pub fn choose(kind: PickerKind) -> Result<Option<PathBuf>, String> {
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let (filter, title) = match kind {
        PickerKind::Media => (
            "Audio and video\0*.mp4;*.mkv;*.webm;*.avi;*.mov;*.m4v;*.mp3;*.flac;*.wav;*.ogg;*.opus;*.m4a;*.aac\0All files\0*.*\0\0",
            "Open audio or video\0",
        ),
        PickerKind::Subtitle => (
            "Subtitles\0*.srt;*.ass;*.ssa;*.vtt\0All files\0*.*\0\0",
            "Load subtitle file\0",
        ),
    };
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let title: Vec<u16> = title.encode_utf16().collect();
    let initial_directory: Vec<u16> = std::env::current_dir()
        .ok()
        .map(|path| path.as_os_str().encode_wide().chain(Some(0)).collect())
        .unwrap_or_else(|| vec![0]);
    let mut path = vec![0_u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrInitialDir: initial_directory.as_ptr(),
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // SAFETY: This dedicated dialog thread owns all buffers and the zero-initialized structure.
    // The synchronous API retains nothing after return; filter/title are double/single terminated.
    // No hooks, native owner handles or callback userdata are supplied. NOCHANGEDIR preserves
    // process path resolution, DONTADDTORECENT avoids writing user media into Windows history.
    if unsafe { GetOpenFileNameW(&mut dialog) } != 0 {
        let end = path
            .iter()
            .position(|unit| *unit == 0)
            .ok_or("The selected path is too long.")?;
        Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
    } else {
        // SAFETY: Called immediately after the dialog on its owning thread; takes no pointers.
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            Ok(None)
        } else {
            Err(format!(
                "The file picker could not open (code {code}). Try Open path instead."
            ))
        }
    }
}

#[cfg(not(windows))]
pub fn choose(_: PickerKind) -> Result<Option<PathBuf>, String> {
    Err("The native file picker is currently available on Windows. Use Open path instead.".into())
}
