//! Windows dialog calls share the audited native boundary. No engine/core is used here.
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::thread::{self, JoinHandle};

/// Chosen paths; empty when the person cancelled.
type Selection = Result<Vec<PathBuf>, String>;

/// Which dialog to show. Media pickers allow several files; the others return at most one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerKind {
    /// Replace the queue with the chosen files.
    Media,
    /// Choose one folder.
    Folder,
    /// Append the chosen files to the queue.
    AddMedia,
    Subtitle,
    ImportPlaylist,
    /// Save dialog for an M3U8 export.
    ExportPlaylist,
}
impl PickerKind {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn multiple(self) -> bool {
        matches!(self, Self::Media | Self::AddMedia)
    }
}

/// Parse an OFN_ALLOWMULTISELECT|OFN_EXPLORER buffer: either one full path, or a directory
/// followed by file names, each NUL-terminated, ending with an empty string.
#[cfg(windows)]
fn split_selection(buffer: &[u16]) -> Result<Vec<PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let too_long = || "The selected paths are too long.".to_string();
    let mut parts = Vec::new();
    let mut start = 0;
    loop {
        let end = buffer
            .get(start..)
            .and_then(|rest| rest.iter().position(|unit| *unit == 0))
            .map(|offset| start + offset)
            .ok_or_else(too_long)?;
        if end == start {
            break;
        }
        parts.push(OsString::from_wide(&buffer[start..end]));
        start = end + 1;
    }
    Ok(match parts.split_first() {
        None => Vec::new(),
        Some((only, [])) => vec![PathBuf::from(only)],
        Some((directory, names)) => names
            .iter()
            .map(|name| PathBuf::from(directory).join(name))
            .collect(),
    })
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

/// The Windows folder dialog. Its COM interface is called through its vtable because the
/// bindings in use carry no COM interfaces.
#[cfg(windows)]
fn choose_folder() -> Selection {
    use std::{ffi::OsString, ffi::c_void, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::{
        Win32::System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
        },
        core::GUID,
    };
    const FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    const IID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    // Slots from shobjidl_core.h, counted from IUnknown.
    const RELEASE: usize = 2;
    const SHOW: usize = 3;
    const SET_OPTIONS: usize = 9;
    const GET_OPTIONS: usize = 10;
    const SET_TITLE: usize = 17;
    const GET_RESULT: usize = 20;
    const ITEM_GET_DISPLAY_NAME: usize = 5;
    // Pick folders, real file-system folders only, and leave no trace in recent items.
    const OPTIONS: u32 = 0x20 | 0x40 | 0x0200_0000;
    const FILE_SYSTEM_PATH: u32 = 0x8005_8000;
    const CANCELLED: i32 = 0x8007_04C7_u32 as i32;
    type Object = *mut c_void;

    /// Function pointer in `slot` of a COM object's vtable.
    ///
    /// # Safety
    /// `object` must be a live COM interface whose vtable has more than `slot` entries.
    unsafe fn method(object: Object, slot: usize) -> *const c_void {
        // SAFETY: A COM interface pointer points to a pointer to its method table (caller).
        unsafe { *(*object.cast::<*const *const c_void>()).add(slot) }
    }
    let failed = |code: i32| {
        Err(format!(
            "The folder picker could not open (code {code:#x}). Drop the folder on the window instead."
        ))
    };
    let title: Vec<u16> = "Open folder\0".encode_utf16().collect();
    // SAFETY: Runs on the dedicated dialog thread, which initializes COM for itself and leaves
    // it afterwards. Each vtable slot is transmuted to its documented `system` signature and
    // called on the live object that owns it. Every returned interface is released once, the
    // returned string is copied before it is freed, and all out-pointers are local variables.
    unsafe {
        let entered = CoInitializeEx(
            ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        if entered < 0 {
            return failed(entered);
        }
        let mut dialog: Object = ptr::null_mut();
        let code = CoCreateInstance(
            &FILE_OPEN_DIALOG,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_FILE_OPEN_DIALOG,
            &mut dialog,
        );
        let release = |object: Object| {
            let call: unsafe extern "system" fn(Object) -> u32 =
                std::mem::transmute(method(object, RELEASE));
            call(object);
        };
        let result = if code < 0 || dialog.is_null() {
            failed(code)
        } else {
            let get_options: unsafe extern "system" fn(Object, *mut u32) -> i32 =
                std::mem::transmute(method(dialog, GET_OPTIONS));
            let set_options: unsafe extern "system" fn(Object, u32) -> i32 =
                std::mem::transmute(method(dialog, SET_OPTIONS));
            let set_title: unsafe extern "system" fn(Object, *const u16) -> i32 =
                std::mem::transmute(method(dialog, SET_TITLE));
            let show: unsafe extern "system" fn(Object, Object) -> i32 =
                std::mem::transmute(method(dialog, SHOW));
            let get_result: unsafe extern "system" fn(Object, *mut Object) -> i32 =
                std::mem::transmute(method(dialog, GET_RESULT));
            let mut options = 0;
            get_options(dialog, &mut options);
            // Without the folder option this would be an ordinary file dialog.
            let mut code = set_options(dialog, options | OPTIONS);
            set_title(dialog, title.as_ptr());
            if code >= 0 {
                code = show(dialog, ptr::null_mut());
            }
            let mut item: Object = ptr::null_mut();
            if code >= 0 {
                code = get_result(dialog, &mut item);
            }
            let result = if code == CANCELLED {
                Ok(Vec::new())
            } else if code < 0 || item.is_null() {
                failed(code)
            } else {
                let display_name: unsafe extern "system" fn(Object, u32, *mut *mut u16) -> i32 =
                    std::mem::transmute(method(item, ITEM_GET_DISPLAY_NAME));
                let mut text: *mut u16 = ptr::null_mut();
                let code = display_name(item, FILE_SYSTEM_PATH, &mut text);
                let result = if code < 0 || text.is_null() {
                    failed(code)
                } else {
                    let length = (0..).take_while(|i| *text.add(*i) != 0).count();
                    let path = OsString::from_wide(std::slice::from_raw_parts(text, length));
                    CoTaskMemFree(text.cast());
                    Ok(vec![PathBuf::from(path)])
                };
                release(item);
                result
            };
            release(dialog);
            result
        };
        CoUninitialize();
        result
    }
}

#[cfg(windows)]
pub fn choose(kind: PickerKind) -> Selection {
    if kind == PickerKind::Folder {
        return choose_folder();
    }
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
    };
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    const MEDIA: &str = "Audio and video\0*.mp4;*.mkv;*.webm;*.avi;*.mov;*.m4v;*.mp3;*.flac;*.wav;*.ogg;*.opus;*.m4a;*.aac;*.wmv;*.flv;*.mpg;*.mpeg;*.ts;*.m2ts;*.ogv;*.3gp;*.wma;*.aiff;*.mka\0All files\0*.*\0\0";
    const PLAYLISTS: &str = "Playlists\0*.m3u8;*.m3u\0\0";
    let (filter, title) = match kind {
        PickerKind::Media | PickerKind::Folder => (MEDIA, "Open audio or video\0"),
        PickerKind::AddMedia => (MEDIA, "Add to queue\0"),
        PickerKind::Subtitle => (
            "Subtitles\0*.srt;*.ass;*.ssa;*.vtt\0All files\0*.*\0\0",
            "Load subtitle file\0",
        ),
        PickerKind::ImportPlaylist => (PLAYLISTS, "Import playlist\0"),
        PickerKind::ExportPlaylist => ("M3U8 playlist\0*.m3u8\0\0", "Export playlist\0"),
    };
    let saving = kind == PickerKind::ExportPlaylist;
    let extension: Vec<u16> = "m3u8\0".encode_utf16().collect();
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
        lpstrDefExt: if saving {
            extension.as_ptr()
        } else {
            std::ptr::null()
        },
        Flags: OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | if saving {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            }
            | if kind.multiple() {
                OFN_ALLOWMULTISELECT
            } else {
                0
            },
        ..Default::default()
    };
    // SAFETY: This dedicated dialog thread owns all buffers and the zero-initialized structure.
    // The synchronous API retains nothing after return; filter/title/extension are
    // double/single terminated and outlive the call. No hooks, native owner handles or
    // callback userdata are supplied. NOCHANGEDIR preserves process path resolution,
    // DONTADDTORECENT avoids writing user media into Windows history.
    let accepted = unsafe {
        if saving {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if accepted != 0 {
        if kind.multiple() {
            return split_selection(&path);
        }
        let end = path
            .iter()
            .position(|unit| *unit == 0)
            .ok_or("The selected path is too long.")?;
        Ok(vec![PathBuf::from(OsString::from_wide(&path[..end]))])
    } else {
        // SAFETY: Called immediately after the dialog on its owning thread; takes no pointers.
        let code = unsafe { CommDlgExtendedError() };
        if code == 0 {
            Ok(Vec::new())
        } else {
            Err(format!(
                "The file picker could not open (code {code}). Try Open path instead."
            ))
        }
    }
}

#[cfg(not(windows))]
pub fn choose(_: PickerKind) -> Selection {
    Err("The native file picker is currently available on Windows. Use Open path instead.".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn wide(parts: &[&str]) -> Vec<u16> {
        let mut out = Vec::new();
        for part in parts {
            out.extend(part.encode_utf16());
            out.push(0);
        }
        out.push(0);
        out
    }

    #[test]
    fn multiselect_buffers_split_into_full_paths() {
        assert_eq!(
            split_selection(&wide(&["C:/Media/a.mkv"])).unwrap(),
            vec![PathBuf::from("C:/Media/a.mkv")]
        );
        assert_eq!(
            split_selection(&wide(&["C:/Media", "a.mkv", "हिन्दी.mp3"])).unwrap(),
            vec![
                PathBuf::from("C:/Media").join("a.mkv"),
                PathBuf::from("C:/Media").join("हिन्दी.mp3")
            ]
        );
        assert!(split_selection(&wide(&[])).unwrap().is_empty());
        let unterminated: Vec<u16> = "C:/x".encode_utf16().collect();
        assert!(split_selection(&unterminated).is_err());
    }
}
