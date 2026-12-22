//! Icon in the Windows notification area. One dedicated thread owns the icon, a hidden window
//! that receives its messages, and its menu, so an open menu never holds up the player.
use crate::shortcuts::Command;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicIsize, Ordering},
    mpsc::{self, Receiver},
};
use std::thread::{self, JoinHandle};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayEvent {
    /// The icon was clicked, or the first menu entry was chosen.
    ToggleWindow,
    Command(Command),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayState {
    pub tip: String,
    pub items: Vec<TrayItem>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TrayItem {
    pub event: TrayEvent,
    pub label: String,
    pub enabled: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<TrayState>,
    /// The hidden window; zero before it exists and after it is gone.
    window: AtomicIsize,
    shown: AtomicBool,
}
impl Shared {
    fn state(&self) -> TrayState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The icon; dropping this removes it.
pub struct Tray {
    receiver: Receiver<TrayEvent>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl Tray {
    /// `notify` runs after each event is queued.
    pub fn start(state: TrayState, notify: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(16);
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            ..Shared::default()
        });
        let owned = shared.clone();
        let thread = thread::Builder::new()
            .name("tray-icon".into())
            .spawn(move || {
                native::run(
                    owned,
                    Box::new(move |event| {
                        // A full queue means the window is not responding; drop the click.
                        let _ = sender.try_send(event);
                        notify();
                    }),
                );
            })?;
        Ok(Self {
            receiver,
            shared,
            thread: Some(thread),
        })
    }
    pub fn try_event(&self) -> Option<TrayEvent> {
        self.receiver.try_recv().ok()
    }
    /// Whether Windows shows the icon, so a hidden window can be brought back.
    pub fn shown(&self) -> bool {
        self.shared.shown.load(Ordering::Acquire)
    }
    pub fn update(&self, state: TrayState) {
        *self
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = state;
        native::post(&self.shared, native::UPDATE);
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            while !thread.is_finished() {
                native::post(&self.shared, native::CLOSE);
                thread::sleep(std::time::Duration::from_millis(5));
            }
            if thread.join().is_err() {
                tracing::warn!("tray_thread_failed");
            }
        }
    }
}

#[cfg(windows)]
mod native {
    use super::{Shared, TrayEvent};
    use std::{
        cell::RefCell,
        ptr::null_mut,
        sync::{Arc, atomic::Ordering},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
                DestroyMenu, DestroyWindow, DispatchMessageW, EndMenu, GetCursorPos, GetMessageW,
                GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW,
                LoadImageW, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
                RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
                SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
                TranslateMessage, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WM_USER, WNDCLASSW,
            },
        },
    };

    const ICON: u32 = WM_APP + 1;
    pub const UPDATE: u32 = WM_APP + 2;
    pub const CLOSE: u32 = WM_APP + 3;
    // NIN_SELECT and NIN_KEYSELECT: a click, or Enter while the icon has focus.
    const SELECT: u32 = WM_USER;
    const KEY_SELECT: u32 = WM_USER + 1;

    struct Icon {
        shared: Arc<Shared>,
        emit: Box<dyn Fn(TrayEvent)>,
        image: HICON,
        /// Windows broadcasts this when the taskbar starts, for example after Explorer restarts.
        taskbar_created: u32,
        menu_open: bool,
    }
    thread_local! {
        /// Owned by the tray thread. Never borrowed while calling into Windows' menu loop.
        static CURRENT: RefCell<Option<Icon>> = const { RefCell::new(None) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
    fn data(window: HWND, image: HICON, tip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: ICON,
            hIcon: image,
            ..NOTIFYICONDATAW::default()
        };
        // Whole characters only: a cut surrogate pair would show as a broken character.
        let mut used = 0;
        for character in tip.chars() {
            let mut units = [0; 2];
            let units = character.encode_utf16(&mut units);
            if used + units.len() >= data.szTip.len() {
                break;
            }
            data.szTip[used..used + units.len()].copy_from_slice(units);
            used += units.len();
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        data
    }
    fn send(window: HWND, message: u32) {
        CURRENT.with_borrow(|current| {
            let Some(icon) = current else { return };
            let data = data(window, icon.image, &icon.shared.state().tip);
            // SAFETY: `data` is a complete NOTIFYICONDATAW that outlives both calls. Its window and
            // icon belong to this thread and stay alive until the icon has been deleted.
            unsafe {
                let done = Shell_NotifyIconW(message, &data) != 0;
                if message == NIM_ADD {
                    if done {
                        Shell_NotifyIconW(NIM_SETVERSION, &data);
                    }
                    icon.shared.shown.store(done, Ordering::Release);
                }
            }
        });
    }
    fn emit(event: TrayEvent) {
        CURRENT.with_borrow(|current| {
            if let Some(icon) = current {
                (icon.emit)(event);
            }
        });
    }
    fn set_menu_open(open: bool) -> bool {
        CURRENT.with_borrow_mut(|current| {
            current
                .as_mut()
                .is_some_and(|icon| std::mem::replace(&mut icon.menu_open, open))
        })
    }
    fn menu(window: HWND) {
        let Some(items) =
            CURRENT.with_borrow(|current| current.as_ref().map(|icon| icon.shared.state().items))
        else {
            return;
        };
        if set_menu_open(true) {
            return;
        }
        // SAFETY: The menu is created, used and destroyed here on the thread that owns `window`.
        // Label buffers outlive the calls that copy them; `point` is a live local. No borrow of
        // CURRENT is held, because TrackPopupMenu runs this window's procedure again.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                set_menu_open(false);
                return;
            }
            for (id, item) in (1_usize..).zip(&items) {
                // The first entry shows or hides the window; the rest control playback.
                if id == 2 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
                let grayed = if item.enabled { 0 } else { MF_GRAYED };
                // An ampersand would underline the next letter instead of being shown.
                let label = wide(&item.label.replace('&', "&&"));
                AppendMenuW(menu, MF_STRING | grayed, id, label.as_ptr());
            }
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            // Without this the menu would stay open when the person clicks elsewhere.
            SetForegroundWindow(window);
            let chosen = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                window,
                std::ptr::null(),
            );
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            chosen
        };
        set_menu_open(false);
        if let Some(item) = usize::try_from(chosen)
            .ok()
            .and_then(|id| items.get(id.checked_sub(1)?))
        {
            emit(item.event);
        }
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            ICON => {
                match lparam as u32 & 0xFFFF {
                    SELECT | KEY_SELECT => emit(TrayEvent::ToggleWindow),
                    WM_CONTEXTMENU => menu(window),
                    _ => {}
                }
                return 0;
            }
            UPDATE => {
                send(window, NIM_MODIFY);
                return 0;
            }
            CLOSE => {
                // SAFETY: Both act on this thread's own menu and window. An open menu is ended
                // first; the owner repeats CLOSE until the thread has finished.
                unsafe {
                    if CURRENT
                        .with_borrow(|current| current.as_ref().is_some_and(|icon| icon.menu_open))
                    {
                        EndMenu();
                    } else {
                        DestroyWindow(window);
                    }
                }
                return 0;
            }
            WM_DESTROY => {
                send(window, NIM_DELETE);
                // SAFETY: Takes a value; ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                return 0;
            }
            _ => {}
        }
        if CURRENT.with_borrow(|current| {
            current
                .as_ref()
                .is_some_and(|icon| icon.taskbar_created != 0 && icon.taskbar_created == message)
        }) {
            send(window, NIM_ADD);
            return 0;
        }
        // SAFETY: Forwards the unchanged arguments Windows passed to this window procedure.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    pub fn run(shared: Arc<Shared>, emit: Box<dyn Fn(TrayEvent)>) {
        let class = wide("HushframeTray");
        // SAFETY: All handles are created, used and freed on this thread. String buffers outlive
        // the calls that read them. Registering the class again after an earlier icon fails
        // harmlessly because the class and its procedure are identical. A normal hidden window is
        // used because message-only windows do not get the taskbar broadcast. Resource 1 is the
        // application icon from build.rs; test programs without it use the system icon, which is
        // shared and must not be destroyed.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let description = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..WNDCLASSW::default()
            };
            RegisterClassW(&description);
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                std::ptr::null(),
            );
            if window.is_null() {
                tracing::warn!("tray_window_failed");
                return;
            }
            let own = LoadImageW(
                module,
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            );
            let image = if own.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                own
            };
            CURRENT.set(Some(Icon {
                shared: shared.clone(),
                emit,
                image,
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                menu_open: false,
            }));
            send(window, NIM_ADD);
            shared.window.store(window as isize, Ordering::Release);
            let mut message = MSG::default();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            shared.window.store(0, Ordering::Release);
            shared.shown.store(false, Ordering::Release);
            CURRENT.set(None);
            if !own.is_null() {
                DestroyIcon(own);
            }
        }
    }
    pub fn post(shared: &Shared, message: u32) {
        let window = shared.window.load(Ordering::Acquire);
        if window != 0 {
            // SAFETY: A value-only message. If the window is already gone the call just fails.
            unsafe { PostMessageW(window as HWND, message, 0, 0) };
        }
    }
}
#[cfg(not(windows))]
mod native {
    use super::{Shared, TrayEvent};
    use std::sync::Arc;
    pub const UPDATE: u32 = 0;
    pub const CLOSE: u32 = 0;
    pub fn run(_: Arc<Shared>, _: Box<dyn Fn(TrayEvent)>) {}
    pub fn post(_: &Shared, _: u32) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_APP, WM_USER};

    #[test]
    fn clicks_arrive_and_the_icon_goes_away_with_its_owner() {
        let state = TrayState {
            tip: "Test 🎬".repeat(60),
            items: Vec::new(),
        };
        let tray = Tray::start(state.clone(), || {}).unwrap();
        let since = Instant::now();
        while tray.shared.window.load(Ordering::Acquire) == 0 {
            assert!(since.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(2));
        }
        tray.update(state);
        // SAFETY: A value-only message to the live window of this test's own tray thread, the
        // same one Windows sends for a click.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                tray.shared.window.load(Ordering::Acquire) as _,
                WM_APP + 1,
                0,
                WM_USER as isize | 1 << 16,
            )
        };
        assert_eq!(
            tray.receiver.recv_timeout(Duration::from_secs(5)),
            Ok(TrayEvent::ToggleWindow)
        );
        let shared = tray.shared.clone();
        let since = Instant::now();
        drop(tray);
        assert!(since.elapsed() < Duration::from_secs(2));
        assert!(!shared.shown.load(Ordering::Acquire));
    }
}
