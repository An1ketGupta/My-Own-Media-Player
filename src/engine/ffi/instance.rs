//! Hand files to a Hushframe window that is already open, over a local named pipe.
//!
//! The pipe accepts only local, same-user writers: remote clients are rejected, and the default
//! security descriptor gives other accounts no write access. Messages are bounded and hold paths
//! only; the receiving window treats them exactly like dropped files.
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};
use std::thread::{self, JoinHandle};

const MAGIC: &[u8; 8] = b"HSFOPEN1";
const MAX_MESSAGE: usize = 8 * 1024 * 1024;

/// Pipe name for one set of saved data, so isolated test data never reaches the normal window.
pub fn instance_name(database: &Path) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(database.as_os_str().as_encoded_bytes());
    let hex: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!(r"\\.\pipe\hushframe-{hex}")
}

#[cfg(windows)]
fn encode(paths: &[PathBuf]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut out = MAGIC.to_vec();
    for path in paths {
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        out.extend((units.len() as u32).to_le_bytes());
        out.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
    }
    out
}
/// `None` for anything that is not a complete, well-formed message.
#[cfg(windows)]
fn decode(message: &[u8]) -> Option<Vec<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    let mut rest = message.strip_prefix(MAGIC)?;
    let mut paths = Vec::new();
    while !rest.is_empty() {
        let (length, tail) = rest.split_first_chunk::<4>()?;
        let bytes = (u32::from_le_bytes(*length) as usize).checked_mul(2)?;
        let (text, tail) = tail.split_at_checked(bytes)?;
        let units: Vec<u16> = text
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        paths.push(std::ffi::OsString::from_wide(&units).into());
        rest = tail;
    }
    Some(paths)
}

/// Receives files from later launches. Dropping it closes the pipe.
pub struct InstanceServer {
    receiver: Receiver<Vec<PathBuf>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
#[cfg(windows)]
fn interrupt(thread: &JoinHandle<()>) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    // SAFETY: The JoinHandle keeps the thread handle valid for the call. It only cancels this
    // thread's own pending pipe wait or read; with none pending it fails without effect.
    unsafe {
        CancelSynchronousIo(thread.as_raw_handle());
    }
}
#[cfg(not(windows))]
fn interrupt(_: &JoinHandle<()>) {}
impl InstanceServer {
    /// `None` when another window already receives files for this data, or pipes are unavailable.
    #[cfg(windows)]
    pub fn start(name: String, notify: impl Fn() + Send + 'static) -> Option<Self> {
        use std::io::Read;
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::{
            Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE},
            Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
            System::Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
            },
        };
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call; null security attributes select
        // the default descriptor. The returned handle is checked and owned below.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                64 * 1024,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        // SAFETY: A valid, uniquely owned handle just created above; File closes it exactly once.
        let mut pipe = unsafe { std::fs::File::from_raw_handle(handle) };
        let (sender, receiver) = mpsc::sync_channel(16);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = thread::Builder::new()
            .name("open-files".into())
            .spawn(move || {
                while !stopping.load(Ordering::Acquire) {
                    // SAFETY: `pipe` keeps the handle live on this thread; a null OVERLAPPED is
                    // valid for a blocking pipe. GetLastError follows immediately.
                    let connected = unsafe {
                        ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) != 0
                            || GetLastError() == ERROR_PIPE_CONNECTED
                    };
                    if !connected {
                        break;
                    }
                    let mut message = Vec::new();
                    let read = (&mut pipe)
                        .take(MAX_MESSAGE as u64)
                        .read_to_end(&mut message);
                    // SAFETY: Same live handle; disconnecting readies it for the next client.
                    unsafe { DisconnectNamedPipe(pipe.as_raw_handle()) };
                    // A closing writer ends the read with a broken-pipe error or end of file.
                    let ended = match read {
                        Ok(_) => true,
                        Err(error) => error.kind() == std::io::ErrorKind::BrokenPipe,
                    };
                    if ended
                        && message.len() < MAX_MESSAGE
                        && let Some(paths) = decode(&message)
                    {
                        if sender.try_send(paths).is_err() {
                            tracing::warn!("open_request_dropped");
                        }
                        notify();
                    }
                }
            })
            .ok()?;
        Some(Self {
            receiver,
            stop,
            thread: Some(thread),
        })
    }
    #[cfg(not(windows))]
    pub fn start(_: String, _: impl Fn() + Send + 'static) -> Option<Self> {
        None
    }
    /// Files from another launch. An empty list only asks for the window to come forward.
    pub fn try_files(&self) -> Option<Vec<PathBuf>> {
        self.receiver.try_recv().ok()
    }
}
impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            while !thread.is_finished() {
                // Also ends a read from a sender that connected and then stopped responding.
                interrupt(&thread);
                thread::sleep(std::time::Duration::from_millis(5));
            }
            let _ = thread.join();
        }
    }
}

/// Send files to the window that owns `name`. False when there is none, so the caller opens its
/// own window instead.
#[cfg(windows)]
pub fn send_to_instance(name: &str, paths: &[PathBuf]) -> bool {
    use std::io::Write;
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Storage::FileSystem::SECURITY_IDENTIFICATION, System::Pipes::GetNamedPipeServerProcessId,
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    };
    const PIPE_BUSY: i32 = 231;
    // Paths are relative to this process, not to the window that receives them.
    let absolute: Vec<PathBuf> = paths
        .iter()
        .map(|path| {
            // A web address stays as it is, so the window can say it is not supported.
            if crate::playlist::is_url(&path.to_string_lossy()) {
                return path.clone();
            }
            std::path::absolute(path).unwrap_or_else(|_| path.clone())
        })
        .collect();
    let message = encode(&absolute);
    if message.len() >= MAX_MESSAGE {
        return false;
    }
    for _ in 0..40 {
        // The receiver may learn who sent the files but never act as this user.
        let pipe = std::fs::OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(name);
        match pipe {
            Ok(mut pipe) => {
                let mut process = 0;
                // SAFETY: Live pipe handle and a writable u32 for the call. Letting that process
                // take the foreground passes on this launch's own permission and nothing else.
                unsafe {
                    if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut process) != 0 {
                        AllowSetForegroundWindow(process);
                    }
                }
                // Flushing waits until the other window's reader has taken the message.
                return pipe.write_all(&message).is_ok() && pipe.sync_all().is_ok();
            }
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) => {
                thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(_) => return false,
        }
    }
    false
}
#[cfg(not(windows))]
pub fn send_to_instance(_: &str, _: &[PathBuf]) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn messages_round_trip_and_malformed_ones_are_rejected() {
        let paths = vec![PathBuf::from("C:/ünï 曲.mp4"), PathBuf::from("D:/b")];
        let message = encode(&paths);
        assert_eq!(decode(&message), Some(paths));
        assert_eq!(decode(MAGIC), Some(Vec::new()));
        assert_eq!(decode(b""), None);
        assert_eq!(decode(b"other"), None);
        assert_eq!(decode(&message[..message.len() - 1]), None);
        let mut huge = MAGIC.to_vec();
        huge.extend(u32::MAX.to_le_bytes());
        assert_eq!(decode(&huge), None);
    }

    #[test]
    fn a_second_launch_reaches_the_first_and_the_pipe_closes_with_it() {
        let name = instance_name(Path::new(&format!("test-{}", std::process::id())));
        assert!(!send_to_instance(&name, &["C:/a.mp4".into()]));
        let server = InstanceServer::start(name.clone(), || {}).unwrap();
        assert!(
            InstanceServer::start(name.clone(), || {}).is_none(),
            "one owner"
        );
        for file in ["C:/one.mp4", "C:/two 曲.mp4"] {
            assert!(send_to_instance(&name, &[file.into()]));
            let since = Instant::now();
            let received = loop {
                if let Some(files) = server.try_files() {
                    break files;
                }
                assert!(since.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(received, [std::path::absolute(file).unwrap()]);
        }
        // A sender that connects and then hangs must not keep the window from closing.
        let stuck = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
        thread::sleep(Duration::from_millis(50));
        let since = Instant::now();
        drop(server);
        assert!(since.elapsed() < Duration::from_secs(1));
        drop(stuck);
        assert!(!send_to_instance(&name, &["C:/a.mp4".into()]));
    }
}
