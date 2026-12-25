//! Tells when Windows can take the next picture of a layer.
//!
//! Handing over a picture while the last one still waits for the display blocks the caller until
//! the display took it. A video with as many frames as the display shows pictures would then keep
//! the window's thread waiting almost all the time, and clicks with it. So the thread asks first
//! and goes on with other work until a message says that it is time.
use std::{
    ffi::c_void,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{Win32::Foundation::HANDLE, core::Owned};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::Threading::{
        RegisterWaitForSingleObject, UnregisterWaitEx, WT_EXECUTEINWAITTHREAD, WT_EXECUTEONLYONCE,
        WaitForSingleObject,
    },
};

/// Asks the window's thread to look again. Called from another thread; must not block.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Draw anyway after this long: a display that is off may never answer. The engine drops a frame
/// that waits for 200 ms.
const LONGEST_MS: u32 = 100;

struct Signal {
    arrived: AtomicBool,
    wake: Wake,
}
/// Runs on a thread of Windows' own.
unsafe extern "system" fn arrived(signal: *mut c_void, _timed_out: bool) {
    // SAFETY: `Turn` keeps the box until this wait is taken back, which waits for this call.
    let signal = unsafe { &*signal.cast::<Signal>() };
    signal.arrived.store(true, Ordering::Release);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (signal.wake)()));
}

/// Belongs to one swap chain and to the window's thread.
pub struct Turn {
    /// Windows signals it once for each picture that the display took.
    free: Owned<HANDLE>,
    signal: Box<Signal>,
    waiting: Option<*mut c_void>,
    /// The next picture can be handed over at once.
    ours: bool,
}
impl Turn {
    /// `free` is the swap chain's own waitable object, which the caller owns and gives away.
    pub fn new(free: Owned<HANDLE>, wake: Wake) -> Self {
        Self {
            free,
            signal: Box::new(Signal {
                arrived: AtomicBool::new(false),
                wake,
            }),
            waiting: None,
            ours: false,
        }
    }
    fn signalled(&self, limit_ms: u32) -> bool {
        // SAFETY: Live handle of our own.
        unsafe { WaitForSingleObject(self.free.0, limit_ms) == WAIT_OBJECT_0 }
    }
    /// Whether the next picture can be handed over without waiting. If not, `wake` is called once
    /// that has changed.
    pub fn ready(&mut self) -> bool {
        if self.ours {
            return true;
        }
        if self.waiting.is_some() {
            if !self.signal.arrived.load(Ordering::Acquire) {
                return false;
            }
            self.stop_waiting();
        } else if !self.signalled(0) {
            return !self.wait();
        }
        // One picture at a time, also after some were handed over without an answer.
        while self.signalled(0) {}
        self.ours = true;
        true
    }
    /// Start to wait in the background. `false` if Windows refuses.
    fn wait(&mut self) -> bool {
        let mut waiting = std::ptr::null_mut();
        let signal: *const Signal = &*self.signal;
        // SAFETY: Live handle and writable output. The signal's box outlives the wait: it is only
        // dropped after `stop_waiting`, and the box is never moved out of.
        let started = unsafe {
            RegisterWaitForSingleObject(
                &mut waiting,
                self.free.0,
                Some(arrived),
                signal.cast(),
                LONGEST_MS,
                WT_EXECUTEINWAITTHREAD | WT_EXECUTEONLYONCE,
            )
        } != 0;
        self.waiting = started.then_some(waiting);
        started
    }
    /// Take the wait back. Returns whether it had been answered.
    fn stop_waiting(&mut self) -> bool {
        let Some(waiting) = self.waiting.take() else {
            return false;
        };
        // SAFETY: A wait of our own, taken back once. The call returns after a callback that is
        // already running, which only posts a message and never waits for this thread.
        unsafe { UnregisterWaitEx(waiting, INVALID_HANDLE_VALUE) };
        self.signal.arrived.swap(false, Ordering::AcqRel)
    }
    /// Use the turn for a picture. Without one, wait for it as `Present` would, but not for ever.
    pub fn take(&mut self) {
        if !self.ready() && !self.stop_waiting() {
            self.signalled(LONGEST_MS);
        }
        self.ours = false;
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.stop_waiting();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};
    use windows_sys::Win32::System::Threading::{CreateSemaphoreW, ReleaseSemaphore};

    /// A turn whose display is this test, and the messages it sends.
    fn turn() -> (Turn, *mut c_void, mpsc::Receiver<()>) {
        // SAFETY: No name or attributes; a semaphore of our own, like the one of a swap chain.
        let free = unsafe { CreateSemaphoreW(std::ptr::null(), 1, 16, std::ptr::null()) };
        assert!(!free.is_null());
        let (sender, woken) = mpsc::channel();
        let wake: Wake = Arc::new(move || {
            let _ = sender.send(());
        });
        // SAFETY: A new handle with this one owner.
        (
            Turn::new(unsafe { Owned::new(HANDLE(free)) }, wake),
            free,
            woken,
        )
    }
    fn show(free: *mut c_void) {
        // SAFETY: Live semaphore, which the turn of the same test owns.
        assert!(unsafe { ReleaseSemaphore(free, 1, std::ptr::null_mut()) } != 0);
    }

    #[test]
    fn a_picture_waits_for_the_one_before_without_blocking() {
        let (mut turn, free, woken) = turn();
        assert!(turn.ready() && turn.ready(), "Asking uses nothing up");
        turn.take();
        assert!(!turn.ready() && !turn.ready());
        assert!(woken.try_recv().is_err());
        show(free);
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(turn.ready());
        turn.take();
        assert!(!turn.ready());
    }
    #[test]
    fn a_display_that_never_answers_holds_nothing_up_for_ever() {
        let (mut turn, free, woken) = turn();
        turn.take();
        assert!(!turn.ready());
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(turn.ready());
        turn.take();
        // Late answers count as one.
        show(free);
        show(free);
        assert!(turn.ready());
        turn.take();
        assert!(!turn.ready());
    }
    #[test]
    fn a_wait_ends_with_its_layer() {
        let (mut turn, _, woken) = turn();
        turn.take();
        assert!(!turn.ready());
        drop(turn);
        assert!(woken.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
