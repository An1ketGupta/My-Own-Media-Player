//! Previous, play/pause and next buttons under the window's taskbar preview.
//! Its window hook also keeps fullscreen off the driver's exclusive path (`avoid_exact_cover`) and
//! corrects the area of a maximized or fullscreen window (`correct_frameless_area`).
//! Everything here runs on the window's own thread.
use crate::shortcuts::Command;

/// What the buttons show; labels are for previous, play/pause and next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskbarState {
    pub playing: bool,
    pub can_play: bool,
    pub can_step: bool,
    pub labels: [String; 3],
}

const COMMANDS: [Command; 3] = [Command::Previous, Command::PlayPause, Command::Next];

#[derive(Clone, Copy)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}
impl Glyph {
    /// Whether a point is part of the symbol; the drawing area is -1 to 1 in both directions.
    fn covers(self, x: f32, y: f32) -> bool {
        let triangle = |left: f32, right: f32, half: f32| {
            x >= left && x <= right && y.abs() <= half * (right - x) / (right - left)
        };
        let next = |x: f32| {
            let tip = (-0.7..=0.4).contains(&x) && y.abs() <= 0.7 * (0.4 - x) / 1.1;
            tip || ((0.4..=0.7).contains(&x) && y.abs() <= 0.7)
        };
        match self {
            Self::Play => triangle(-0.55, 0.75, 0.8),
            Self::Pause => y.abs() <= 0.7 && (0.2..=0.6).contains(&x.abs()),
            Self::Next => next(x),
            Self::Previous => next(-x),
        }
    }
    /// Premultiplied-free BGRA pixels, top row first: white with a dark edge, so the symbol is
    /// readable on both light and dark taskbars.
    fn pixels(self, size: usize) -> Vec<u8> {
        const SAMPLES: usize = 4;
        let coverage = |column: isize, row: isize| {
            let mut inside = 0;
            for sample in 0..SAMPLES * SAMPLES {
                let at = |pixel: isize, offset: usize| {
                    (pixel as f32 + (offset as f32 + 0.5) / SAMPLES as f32) / size as f32 * 2.0
                        - 1.0
                };
                inside += usize::from(
                    self.covers(at(column, sample % SAMPLES), at(row, sample / SAMPLES)),
                );
            }
            inside as f32 / (SAMPLES * SAMPLES) as f32
        };
        let mut out = Vec::with_capacity(size * size * 4);
        for row in 0..size as isize {
            for column in 0..size as isize {
                let white = coverage(column, row);
                let mut edge = white;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    edge = edge.max(coverage(column + dx, row + dy) * 0.75);
                }
                let shade = if edge > 0.0 { white / edge } else { 0.0 };
                let tone = (40.0 + 215.0 * shade.min(1.0)) as u8;
                out.extend([tone, tone, tone, (edge * 255.0) as u8]);
            }
        }
        out
    }
}

#[cfg(windows)]
pub use native::Taskbar;
#[cfg(windows)]
mod native {
    use super::{COMMANDS, Glyph, TaskbarState};
    use crate::engine::ffi::{
        com::{Object, method, release},
        display::{avoid_exact_cover, correct_frameless_area},
    };
    use crate::shortcuts::Command;
    use std::{
        cell::{Cell, RefCell},
        collections::VecDeque,
        ptr::null_mut,
        rc::Rc,
    };
    use windows_sys::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::{
                Shell::{
                    DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON,
                    THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON,
                    TaskbarList,
                },
                WindowsAndMessaging::{
                    CreateIcon, DestroyIcon, GetSystemMetrics, HICON, RegisterWindowMessageW,
                    SM_CXSMICON, WM_COMMAND, WM_NCCALCSIZE, WM_NCDESTROY, WM_WINDOWPOSCHANGING,
                },
            },
        },
        core::GUID,
    };

    const TASKBAR_LIST_3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);
    // Slots from shobjidl_core.h, counted from IUnknown.
    const INITIALIZE: usize = 3;
    const ADD_BUTTONS: usize = 15;
    const UPDATE_BUTTONS: usize = 16;
    const SUBCLASS: usize = 0x4855_5348;
    const WAITING: usize = 16;

    struct Buttons {
        window: HWND,
        /// Windows sends this each time the window gets a taskbar button.
        created: u32,
        list: Cell<Object>,
        added: Cell<bool>,
        attached: Cell<bool>,
        /// Previous, play, pause, next.
        icons: [HICON; 4],
        state: RefCell<TaskbarState>,
        clicks: RefCell<VecDeque<Command>>,
        notify: Box<dyn Fn()>,
    }
    impl Buttons {
        fn show(&self) {
            let state = self.state.borrow().clone();
            let play = if state.playing { 2 } else { 1 };
            let mut buttons = [THUMBBUTTON::default(); 3];
            for (index, button) in buttons.iter_mut().enumerate() {
                button.dwMask = THB_ICON | THB_TOOLTIP | THB_FLAGS;
                button.iId = index as u32 + 1;
                button.hIcon = self.icons[[0, play, 3][index]];
                let enabled = [state.can_step, state.can_play, state.can_step][index];
                button.dwFlags = if enabled { THBF_ENABLED } else { THBF_DISABLED };
                let last = button.szTip.len() - 1;
                for (to, unit) in button.szTip[..last]
                    .iter_mut()
                    .zip(state.labels[index].encode_utf16())
                {
                    *to = unit;
                }
            }
            let list = self.list.get();
            if list.is_null() {
                return;
            }
            let slot = if self.added.get() {
                UPDATE_BUTTONS
            } else {
                ADD_BUTTONS
            };
            // SAFETY: `list` is this thread's live ITaskbarList3; both slots have this documented
            // signature. The button array and the icons it names outlive the call. No RefCell is
            // borrowed, because the call may deliver messages to `procedure`.
            let code = unsafe {
                let call: unsafe extern "system" fn(Object, HWND, u32, *const THUMBBUTTON) -> i32 =
                    std::mem::transmute(method(list, slot));
                call(list, self.window, buttons.len() as u32, buttons.as_ptr())
            };
            if code >= 0 {
                self.added.set(true);
            } else {
                tracing::warn!(code, "taskbar_buttons_failed");
            }
        }
        /// The window has a new taskbar button, which starts without preview buttons.
        fn button_created(&self) {
            if self.list.get().is_null() {
                let mut list: Object = null_mut();
                // SAFETY: The window library initialized COM on this thread for drag and drop; if
                // it did not, creation fails and nothing is shown. `list` is a live out-pointer and
                // slot 3 is ITaskbarList::HrInit, which takes only the object.
                unsafe {
                    if CoCreateInstance(
                        &TaskbarList,
                        null_mut(),
                        CLSCTX_INPROC_SERVER,
                        &TASKBAR_LIST_3,
                        &mut list,
                    ) < 0
                        || list.is_null()
                    {
                        tracing::warn!("taskbar_unavailable");
                        return;
                    }
                    let initialize: unsafe extern "system" fn(Object) -> i32 =
                        std::mem::transmute(method(list, INITIALIZE));
                    if initialize(list) < 0 {
                        release(list);
                        return;
                    }
                }
                self.list.set(list);
            }
            self.added.set(false);
            self.show();
        }
    }

    /// Buttons of one window; dropping this stops listening to them.
    pub struct Taskbar {
        /// Shared ownership keeps the address fixed and this type on the attaching thread, where
        /// the window and COM calls belong.
        buttons: Rc<Buttons>,
    }
    impl Taskbar {
        /// Attach to a window of the calling thread, before Windows shows it. `notify` runs after
        /// each click is queued. `None` when Windows refuses.
        pub fn attach(window: isize, notify: impl Fn() + 'static) -> Option<Self> {
            let window = window as HWND;
            let name: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
            // SAFETY: Takes a metric index; `name` is NUL-terminated and outlives the call. Each
            // icon is built from a color buffer of size*size*4 bytes and a mask of
            // size*(size/16 rounded up)*2 bytes, exactly what CreateIcon reads for 32-bit color.
            let (created, icons) = unsafe {
                let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
                let mask = vec![0_u8; (size * ((size + 15) / 16) * 2) as usize];
                let icons = [Glyph::Previous, Glyph::Play, Glyph::Pause, Glyph::Next].map(|g| {
                    let pixels = g.pixels(size as usize);
                    CreateIcon(
                        null_mut(),
                        size,
                        size,
                        1,
                        32,
                        mask.as_ptr(),
                        pixels.as_ptr(),
                    )
                });
                (RegisterWindowMessageW(name.as_ptr()), icons)
            };
            let taskbar = Self {
                buttons: Rc::new(Buttons {
                    window,
                    created,
                    list: Cell::new(null_mut()),
                    added: Cell::new(false),
                    attached: Cell::new(false),
                    icons,
                    state: RefCell::default(),
                    clicks: RefCell::default(),
                    notify: Box::new(notify),
                }),
            };
            let data = Rc::as_ptr(&taskbar.buttons);
            // SAFETY: SetWindowSubclass checks that the window belongs to this thread and fails
            // otherwise. `data` points into an Rc that stays in place until `drop` or
            // WM_NCDESTROY has removed the subclass.
            let attached =
                unsafe { SetWindowSubclass(window, Some(procedure), SUBCLASS, data as usize) } != 0;
            taskbar.buttons.attached.set(attached);
            attached.then_some(taskbar)
        }
        pub fn try_click(&self) -> Option<Command> {
            self.buttons.clicks.borrow_mut().pop_front()
        }
        /// Whether Windows accepted the buttons.
        pub fn shown(&self) -> bool {
            self.buttons.added.get()
        }
        pub fn update(&self, state: &TaskbarState) {
            if *self.buttons.state.borrow() == *state {
                return;
            }
            self.buttons.state.replace(state.clone());
            if self.buttons.added.get() {
                self.buttons.show();
            }
        }
    }
    impl Drop for Taskbar {
        fn drop(&mut self) {
            // SAFETY: Same thread as `attach`. The subclass is removed before its data is freed,
            // the COM reference is given up once, and each icon was created by `attach`.
            unsafe {
                if self.buttons.attached.get() {
                    RemoveWindowSubclass(self.buttons.window, Some(procedure), SUBCLASS);
                }
                if !self.buttons.list.get().is_null() {
                    release(self.buttons.list.get());
                }
                for icon in self.buttons.icons {
                    DestroyIcon(icon);
                }
            }
        }
    }

    unsafe extern "system" fn procedure(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        data: usize,
    ) -> LRESULT {
        // SAFETY: `data` is the Buttons that `attach` registered with this procedure. It is freed
        // only after the subclass is removed, on this same thread, so it is alive here. Only
        // shared references exist; all changes go through Cell and RefCell.
        let buttons = unsafe { &*(data as *const Buttons) };
        if message == buttons.created && message != 0 {
            buttons.button_created();
        } else if message == WM_COMMAND && (wparam >> 16) as u32 & 0xFFFF == THBN_CLICKED {
            if let Some(command) = (wparam & 0xFFFF)
                .checked_sub(1)
                .and_then(|index| COMMANDS.get(index))
            {
                let mut clicks = buttons.clicks.borrow_mut();
                if clicks.len() < WAITING {
                    clicks.push_back(*command);
                }
                drop(clicks);
                (buttons.notify)();
            }
            return 0;
        } else if message == WM_WINDOWPOSCHANGING {
            // SAFETY: Forwards the unchanged arguments first, so the window library can choose the
            // monitor. `lparam` is this message's WINDOWPOS until it returns.
            return unsafe {
                let result = DefSubclassProc(window, message, wparam, lparam);
                avoid_exact_cover(window, lparam as *mut _);
                result
            };
        } else if message == WM_NCCALCSIZE && wparam != 0 {
            // SAFETY: With a nonzero `wparam`, `lparam` is this message's NCCALCSIZE_PARAMS until
            // it returns. The window library changes it first; no reference is held meanwhile.
            return unsafe {
                let area = lparam as *mut RECT;
                let proposed = *area;
                let result = DefSubclassProc(window, message, wparam, lparam);
                correct_frameless_area(window, proposed, area);
                result
            };
        } else if message == WM_NCDESTROY {
            buttons.attached.set(false);
            // SAFETY: Same thread, window and identifiers as the registration.
            unsafe { RemoveWindowSubclass(window, Some(procedure), SUBCLASS) };
        }
        // SAFETY: Forwards the unchanged arguments to the window's own procedure.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }
}
#[cfg(not(windows))]
pub struct Taskbar;
#[cfg(not(windows))]
impl Taskbar {
    pub fn attach(_: isize, _: impl Fn() + 'static) -> Option<Self> {
        None
    }
    pub fn try_click(&self) -> Option<Command> {
        None
    }
    pub fn shown(&self) -> bool {
        false
    }
    pub fn update(&self, _: &TaskbarState) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symbols_fill_their_icon_and_point_the_right_way() {
        for size in [16, 32] {
            let half = |glyph: Glyph, right: bool| -> u32 {
                let pixels = glyph.pixels(size);
                assert_eq!(pixels.len(), size * size * 4);
                (0..size * size)
                    .filter(|i| (i % size >= size / 2) == right)
                    .map(|i| u32::from(pixels[i * 4 + 3]))
                    .sum()
            };
            assert!(half(Glyph::Play, false) > half(Glyph::Play, true));
            assert_eq!(half(Glyph::Pause, false), half(Glyph::Pause, true));
            assert_eq!(half(Glyph::Next, false), half(Glyph::Previous, true));
        }
    }
}
