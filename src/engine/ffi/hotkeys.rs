//! System-wide shortcuts and media keys. One dedicated thread registers them, receives their
//! messages and unregisters them, because Windows ties a registration to its thread.
use crate::shortcuts::{Chord, Command};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
    mpsc::{self, Receiver},
};
use std::thread::{self, JoinHandle};

#[derive(Debug, PartialEq)]
pub enum HotkeyEvent {
    Pressed(Command),
    /// Another program already owns this shortcut.
    Unavailable(String),
}

/// Registered shortcuts; dropping this releases them.
pub struct GlobalHotkeys {
    receiver: Receiver<HotkeyEvent>,
    thread: Option<JoinHandle<()>>,
    native_thread: Arc<AtomicU32>,
}

/// One registration: what it triggers, the text for messages, modifiers and key code.
struct Binding {
    command: Command,
    text: String,
    modifiers: u32,
    code: u32,
}

const MEDIA_KEYS: [(Command, &str, u32); 4] = [
    (Command::PlayPause, "Play/Pause media key", 0xB3),
    (Command::Stop, "Stop media key", 0xB2),
    (Command::Previous, "Previous media key", 0xB1),
    (Command::Next, "Next media key", 0xB0),
];

/// Windows virtual-key code of a chord's key.
fn key_code(key: &str) -> Option<u32> {
    if let [byte] = key.as_bytes() {
        return Some(u32::from(*byte));
    }
    if let Some(number) = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return Some(0x6F + number);
    }
    Some(match key {
        "Backspace" => 0x08,
        "Space" => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "Semicolon" => 0xBA,
        "Equals" => 0xBB,
        "Comma" => 0xBC,
        "Minus" => 0xBD,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "Backtick" => 0xC0,
        "OpenBracket" => 0xDB,
        "Backslash" => 0xDC,
        "CloseBracket" => 0xDD,
        "Quote" => 0xDE,
        _ => return None,
    })
}

fn bindings(chords: Vec<(Command, Chord)>) -> Vec<Binding> {
    const ALT: u32 = 1;
    const CONTROL: u32 = 2;
    const SHIFT: u32 = 4;
    const NO_REPEAT: u32 = 0x4000;
    let mut out: Vec<_> = MEDIA_KEYS
        .iter()
        .map(|(command, text, code)| Binding {
            command: *command,
            text: (*text).to_owned(),
            modifiers: NO_REPEAT,
            code: *code,
        })
        .collect();
    out.extend(chords.into_iter().filter_map(|(command, chord)| {
        let flag = |on: bool, bit: u32| if on { bit } else { 0 };
        Some(Binding {
            command,
            text: chord.to_string(),
            modifiers: flag(chord.alt, ALT)
                | flag(chord.ctrl, CONTROL)
                | flag(chord.shift, SHIFT)
                | flag(!command.repeats(), NO_REPEAT),
            code: key_code(chord.key())?,
        })
    }));
    out
}

impl GlobalHotkeys {
    /// Register the media keys and `chords`. `notify` runs after each event is queued.
    pub fn start(
        chords: Vec<(Command, Chord)>,
        notify: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(64);
        let native_thread = Arc::new(AtomicU32::new(0));
        let id = native_thread.clone();
        let thread = thread::Builder::new()
            .name("global-shortcuts".into())
            .spawn(move || {
                listen(&bindings(chords), &id, |event| {
                    // A full queue means the window is not responding; drop the key press.
                    let _ = sender.try_send(event);
                    notify();
                });
            })?;
        Ok(Self {
            receiver,
            thread: Some(thread),
            native_thread,
        })
    }
    pub fn try_event(&self) -> Option<HotkeyEvent> {
        self.receiver.try_recv().ok()
    }
}
impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            while !thread.is_finished() {
                quit(self.native_thread.load(Ordering::Acquire));
                thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
fn listen(bindings: &[Binding], id: &AtomicU32, emit: impl Fn(HotkeyEvent)) {
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
            WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_HOTKEY},
        },
    };
    let mut message = MSG::default();
    // SAFETY: `message` is a live, writable MSG for each call. A null window means this thread's
    // own queue; PeekMessageW creates that queue before the thread id is published, so a quit
    // message can never be lost. RegisterHotKey takes only values; each successful registration
    // is released on this same thread before it ends.
    unsafe {
        PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        id.store(GetCurrentThreadId(), Ordering::Release);
        let mut registered = Vec::new();
        for (index, binding) in (1_i32..).zip(bindings) {
            if RegisterHotKey(std::ptr::null_mut(), index, binding.modifiers, binding.code) != 0 {
                registered.push(index);
            } else {
                emit(HotkeyEvent::Unavailable(binding.text.clone()));
            }
        }
        // Zero is WM_QUIT and -1 an error; both end the thread.
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            if message.message == WM_HOTKEY
                && let Some(binding) = message
                    .wParam
                    .checked_sub(1)
                    .and_then(|index| bindings.get(index))
            {
                emit(HotkeyEvent::Pressed(binding.command));
            }
        }
        for index in registered {
            UnregisterHotKey(std::ptr::null_mut(), index);
        }
    }
}
#[cfg(windows)]
fn quit(thread: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
    if thread != 0 {
        // SAFETY: Posts a value-only message to our own thread, which has a message queue once
        // its id is published. If it already ended, the call fails without effect.
        unsafe {
            PostThreadMessageW(thread, WM_QUIT, 0, 0);
        }
    }
}
#[cfg(not(windows))]
fn listen(_: &[Binding], _: &AtomicU32, _: impl Fn(HotkeyEvent)) {}
#[cfg(not(windows))]
fn quit(_: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_a_chord_accepts_has_a_code() {
        for key in [
            "A",
            "Z",
            "0",
            "9",
            "F1",
            "F24",
            "Space",
            "Left",
            "PageDown",
            "Home",
            "End",
            "Insert",
            "Delete",
            "Backspace",
            "Comma",
            "Period",
            "Slash",
            "Backslash",
            "Semicolon",
            "Quote",
            "Backtick",
            "Minus",
            "Equals",
            "OpenBracket",
            "CloseBracket",
        ] {
            assert!(Chord::new(false, false, false, key).is_some(), "{key}");
            assert!(key_code(key).is_some(), "{key}");
        }
        assert_eq!(key_code("F1"), Some(0x70));
        assert_eq!(key_code("F24"), Some(0x87));
    }
    #[cfg(windows)]
    #[test]
    fn listeners_deliver_presses_report_conflicts_and_stop_promptly() {
        use std::time::{Duration, Instant};
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_HOTKEY};
        fn wait(hotkeys: &GlobalHotkeys, wanted: &HotkeyEvent) {
            let since = Instant::now();
            // Media keys may be reported unavailable first when another player runs.
            while hotkeys.try_event().as_ref() != Some(wanted) {
                assert!(since.elapsed() < Duration::from_secs(5), "{wanted:?}");
                thread::sleep(Duration::from_millis(2));
            }
        }
        let chord = Chord::parse("Ctrl+Alt+Shift+F23").unwrap();
        let start = || GlobalHotkeys::start(vec![(Command::Mute, chord.clone())], || {}).unwrap();
        let first = start();
        while first.native_thread.load(Ordering::Acquire) == 0 {
            thread::sleep(Duration::from_millis(1));
        }
        // The message Windows posts for the fifth binding, after the four media keys.
        // SAFETY: A value-only message to the live listener thread of this test.
        unsafe { PostThreadMessageW(first.native_thread.load(Ordering::Acquire), WM_HOTKEY, 5, 0) };
        wait(&first, &HotkeyEvent::Pressed(Command::Mute));
        wait(&start(), &HotkeyEvent::Unavailable(chord.to_string()));
        let since = Instant::now();
        drop(first);
        assert!(since.elapsed() < Duration::from_secs(1));
        // Released with its owner, so it can be registered again.
        let again = start();
        thread::sleep(Duration::from_millis(50));
        while let Some(event) = again.try_event() {
            assert_ne!(event, HotkeyEvent::Unavailable(chord.to_string()));
        }
    }
}
