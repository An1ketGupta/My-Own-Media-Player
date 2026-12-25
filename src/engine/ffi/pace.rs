//! Keeps the decoder from running far ahead of the graphics chip.
//!
//! To reach an exact place, the engine decodes every frame since the last complete one as fast as it
//! can. The driver sets aside a buffer for each frame that still waits for the chip, 3 MB in 1080p
//! and 12 MB in 4K, and never gives them back. Waiting for the chip meanwhile keeps their number
//! small. Ordinary playback has few frames waiting, so nothing runs then.
use std::{
    ffi::c_void,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        Graphics::Direct3D11::{
            D3D11_CONTEXT_TYPE_VIDEO, ID3D11DeviceContext, ID3D11DeviceContext3, ID3D11Multithread,
        },
    },
    core::{Interface, Owned},
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST, WaitForSingleObject,
};

/// Rounds that may still wait for the chip. Each covers the frames sent since the one before.
const WAITING: usize = 1;
/// Lets the decoder send the next frames. Too short for a sleep, which takes several times as long,
/// or for giving up the processor: in 2 ms without this thread the decoder can send 20 frames.
const GAP: Duration = Duration::from_micros(100);
/// Longest wait for one round, for a chip that does not answer. A busy one can take over 50 ms.
const ROUND_MS: u32 = 200;
/// The decoder goes on filling its queue after the first picture.
const AFTER: Duration = Duration::from_millis(300);
/// A jump that never reports its end stops counting after this.
const LONGEST: Duration = Duration::from_secs(5);

#[derive(Default)]
struct State {
    /// The engine is catching up until then at the latest.
    until: Option<Instant>,
    ended: bool,
}
/// Tells when the engine is catching up. The worker sets it.
#[derive(Default)]
pub struct Rush {
    state: Mutex<State>,
    changed: Condvar,
}
impl Rush {
    pub fn begin(&self) {
        self.set(|state| state.until = Some(Instant::now() + LONGEST));
    }
    pub fn end(&self) {
        self.set(|state| state.until = state.until.map(|_| Instant::now() + AFTER));
    }
    fn set(&self, change: impl FnOnce(&mut State)) {
        if let Ok(mut state) = self.state.lock() {
            change(&mut state);
            self.changed.notify_all();
        }
    }
    /// Wait until the engine is catching up. `false` when this is over for good.
    fn wait(&self) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        loop {
            if state.ended {
                return false;
            }
            if state.until.is_some_and(|until| Instant::now() < until) {
                return true;
            }
            state.until = None;
            state = match self.changed.wait(state) {
                Ok(state) => state,
                Err(_) => return false,
            };
        }
    }
}

/// The thread that waits for the chip. Ends when dropped.
pub struct Pace {
    rush: Arc<Rush>,
    thread: Option<JoinHandle<()>>,
}
impl Pace {
    /// `None` where Windows cannot tell when the chip has decoded something.
    pub fn new(context: &ID3D11DeviceContext, rush: Arc<Rush>) -> Option<Self> {
        let context: ID3D11DeviceContext3 = context.cast().ok()?;
        let lock: ID3D11Multithread = context.cast().ok()?;
        // SAFETY: Live context. From here on each call to it takes the lock, which the engine's
        // decoder needs as well.
        let _ = unsafe { lock.SetMultithreadProtected(true) };
        let marks: Vec<Owned<HANDLE>> = (0..=WAITING)
            .filter_map(|_| {
                // SAFETY: No name or attributes; an event of our own that resets itself.
                let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
                // SAFETY: Checked to be a new handle, closed once by its only owner.
                (!event.is_null()).then(|| unsafe { Owned::new(HANDLE(event.cast::<c_void>())) })
            })
            .collect();
        if marks.len() <= WAITING {
            return None;
        }
        if let Ok(mut state) = rush.state.lock() {
            state.ended = false;
        }
        // Handles and the protected context may be used from any thread.
        let shared = Shared {
            context,
            lock,
            marks,
        };
        let turn = rush.clone();
        let thread = thread::Builder::new()
            .name("decoder-pace".into())
            .spawn(move || shared.run(&turn))
            .ok()?;
        Some(Self {
            rush,
            thread: Some(thread),
        })
    }
}
impl Drop for Pace {
    fn drop(&mut self) {
        self.rush.set(|state| state.ended = true);
        if let Some(thread) = self.thread.take() {
            // At most one round, which has a time limit.
            let _ = thread.join();
        }
    }
}

struct Shared {
    context: ID3D11DeviceContext3,
    lock: ID3D11Multithread,
    marks: Vec<Owned<HANDLE>>,
}
// SAFETY: The context has multithread protection, Direct3D objects count their references
// atomically, and events belong to no thread.
unsafe impl Send for Shared {}
impl Shared {
    fn run(self, rush: &Rush) {
        // SAFETY: The pseudo handle of this very thread. Without success it is only less exact.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let mut round = 0_usize;
        while rush.wait() {
            let mark = |round: usize| *self.marks[round % self.marks.len()];
            let (now, before) = (mark(round), round.checked_sub(WAITING).map(mark));
            // SAFETY: Live objects. Enter and Leave are paired on this thread, and nothing between
            // them can panic. The events outlive the loop. Flushing
            // changes no state of the context. The decoder waits at the lock meanwhile.
            unsafe {
                self.lock.Enter();
                self.context.Flush1(D3D11_CONTEXT_TYPE_VIDEO, Some(now));
                if let Some(before) = before {
                    WaitForSingleObject(before.0, ROUND_MS);
                }
                self.lock.Leave();
            }
            round = round.wrapping_add(1);
            let left = Instant::now();
            while left.elapsed() < GAP {
                std::hint::spin_loop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rush_begins_ends_and_is_over_for_good() {
        let rush = Arc::new(Rush::default());
        rush.begin();
        assert!(rush.wait());
        rush.end();
        assert!(rush.wait(), "The queue is still filling");
        thread::sleep(AFTER);
        let other = rush.clone();
        let waiting = thread::spawn(move || other.wait());
        rush.begin();
        assert!(waiting.join().unwrap());
        rush.set(|state| state.ended = true);
        assert!(!rush.wait());
    }
}
