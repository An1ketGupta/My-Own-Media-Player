//! Bounded logging: painting only queues bytes; a separate worker owns all log-file I/O.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

use tracing_subscriber::fmt::MakeWriter;

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_RECORD_BYTES: usize = 8 * 1024;
const QUEUE_CAPACITY: usize = 256;
const FILE_COUNT: usize = 5;

enum Message {
    Record(Vec<u8>),
    Shutdown,
}

#[derive(Clone)]
struct QueueWriter {
    sender: SyncSender<Message>,
    dropped: Arc<AtomicU64>,
}

struct RecordWriter {
    queue: QueueWriter,
    record: Vec<u8>,
    truncated: bool,
}

impl Write for RecordWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let remaining = MAX_RECORD_BYTES.saturating_sub(self.record.len());
        self.record
            .extend_from_slice(&bytes[..bytes.len().min(remaining)]);
        self.truncated |= bytes.len() > remaining;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for RecordWriter {
    fn drop(&mut self) {
        if self.truncated {
            self.record.truncate(MAX_RECORD_BYTES - 1);
            self.record.push(b'\n');
        }
        let message = Message::Record(std::mem::take(&mut self.record));
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) =
            self.queue.sender.try_send(message)
        {
            self.queue.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl<'a> MakeWriter<'a> for QueueWriter {
    type Writer = RecordWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RecordWriter {
            queue: self.clone(),
            record: Vec::with_capacity(256),
            truncated: false,
        }
    }
}

/// Keep alive until the window and engine have shut down. Joining occurs outside UI painting.
pub struct DiagnosticsGuard {
    sender: SyncSender<Message>,
    thread: Option<JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
}

impl DiagnosticsGuard {
    pub fn dropped_records(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

impl Drop for DiagnosticsGuard {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn start(directory: &Path) -> io::Result<DiagnosticsGuard> {
    // Startup opens the log before painting begins. Subsequent I/O belongs to the worker.
    let mut log = RotatingLog::open(directory, MAX_FILE_BYTES)?;
    let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
    let dropped = Arc::new(AtomicU64::new(0));
    let worker_dropped = dropped.clone();
    let worker = thread::Builder::new()
        .name("diagnostics".into())
        .spawn(move || {
            let mut failed = false;
            while let Ok(message) = receiver.recv() {
                match message {
                    Message::Record(bytes) => {
                        if failed || log.write_record(&bytes).is_err() {
                            // A storage failure cannot trigger recursive tracing or block playback.
                            // Stop after partial writes too, preserving the bound on actual bytes.
                            failed = true;
                            log.file.take();
                            worker_dropped.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Message::Shutdown => break,
                }
            }
            if let Some(file) = log.file.as_mut() {
                let _ = file.flush();
            }
        })?;
    let mut guard = DiagnosticsGuard {
        sender: sender.clone(),
        thread: Some(worker),
        dropped: dropped.clone(),
    };
    if let Err(error) = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .with_writer(QueueWriter { sender, dropped })
        .try_init()
    {
        let _ = guard.sender.send(Message::Shutdown);
        if let Some(thread) = guard.thread.take() {
            let _ = thread.join();
        }
        return Err(io::Error::other(error.to_string()));
    }
    Ok(guard)
}

struct RotatingLog {
    directory: PathBuf,
    file: Option<File>,
    bytes: u64,
    limit: u64,
}

impl RotatingLog {
    fn open(directory: &Path, limit: u64) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("player.log"))?;
        let bytes = file.metadata()?.len();
        Ok(Self {
            directory: directory.into(),
            file: Some(file),
            bytes,
            limit,
        })
    }

    fn write_record(&mut self, record: &[u8]) -> io::Result<()> {
        if self.bytes.saturating_add(record.len() as u64) > self.limit {
            self.rotate()?;
        }
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("Log rotation failed"))?
            .write_all(record)?;
        self.bytes += record.len() as u64;
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.flush()?;
        }
        // All file handles are closed before Windows renames. A failure leaves logging disabled
        // instead of letting an active file grow beyond the configured bound.
        let oldest = self
            .directory
            .join(format!("player.{}.log", FILE_COUNT - 1));
        if oldest.exists() {
            fs::remove_file(oldest)?;
        }
        for index in (1..FILE_COUNT - 1).rev() {
            let from = self.directory.join(format!("player.{index}.log"));
            if from.exists() {
                fs::rename(
                    from,
                    self.directory.join(format!("player.{}.log", index + 1)),
                )?;
            }
        }
        fs::rename(
            self.directory.join("player.log"),
            self.directory.join("player.1.log"),
        )?;
        self.file = Some(
            OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(self.directory.join("player.log"))?,
        );
        self.bytes = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_queue_drops_diagnostics_without_blocking() {
        let (sender, _receiver) = mpsc::sync_channel(1);
        let dropped = Arc::new(AtomicU64::new(0));
        let queue = QueueWriter {
            sender,
            dropped: dropped.clone(),
        };
        for _ in 0..2 {
            let mut writer = queue.make_writer();
            writer.write_all(b"event\n").unwrap();
        }
        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn oversized_record_has_bounded_storage() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let queue = QueueWriter {
            sender,
            dropped: Arc::new(AtomicU64::new(0)),
        };
        {
            let mut writer = queue.make_writer();
            writer.write_all(&vec![b'x'; MAX_RECORD_BYTES * 2]).unwrap();
        }
        let Message::Record(record) = receiver.recv().unwrap() else {
            panic!("expected record")
        };
        assert_eq!(record.len(), MAX_RECORD_BYTES);
        assert_eq!(record.last(), Some(&b'\n'));
    }

    #[test]
    fn rotation_keeps_five_bounded_files() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("mediaplayer-logs-{}-{unique}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        {
            let mut log = RotatingLog::open(&directory, 16).unwrap();
            for _ in 0..20 {
                log.write_record(b"entry\n").unwrap();
            }
        }
        let files: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(files.len(), FILE_COUNT);
        for file in files {
            assert!(file.metadata().unwrap().len() <= 16);
        }
        fs::remove_dir_all(directory).unwrap();
    }
}
