//! Which files count as media, and bounded folder expansion. Runs off the UI thread.
use crate::{queue::MAX_ENTRIES, tracks::is_subtitle_path};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering as Memory},
    mpsc::{self, Receiver, TryRecvError},
};

pub const EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "m4v", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "mts",
    "vob", "ogv", "3gp", "asf", "divx", "mp3", "flac", "wav", "ogg", "oga", "opus", "m4a", "aac",
    "wma", "aiff", "aif", "alac", "ape", "mka", "ac3", "dts",
];
const MAX_DEPTH: usize = 12;
/// Directory entries examined before a scan stops.
const MAX_VISITED: usize = 200_000;

pub fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// Whether a file most likely holds only sound, by its name.
pub fn is_audio(path: &Path) -> bool {
    const AUDIO: &[&str] = &[
        "mp3", "flac", "wav", "ogg", "oga", "opus", "m4a", "aac", "wma", "aiff", "aif", "alac",
        "ape", "mka", "ac3", "dts",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

/// Whether a path might be a folder and needs `expand` before opening. Never touches the disk.
pub fn needs_expansion(path: &Path) -> bool {
    let playlist = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["m3u", "m3u8"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    });
    !is_media(path) && !is_subtitle_path(path) && !playlist
}

/// A running `expand`. Dropping it abandons the scan without waiting: a disconnected network
/// drive can block a single directory read for many seconds.
pub struct FolderScan {
    receiver: Receiver<Vec<PathBuf>>,
    cancelled: Arc<AtomicBool>,
}
impl FolderScan {
    pub fn start(
        paths: Vec<PathBuf>,
        notify: impl FnOnce() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::Builder::new()
            .name("folder-scan".into())
            .spawn(move || {
                let files = expand(paths, &|| stop.load(Memory::Acquire));
                if sender.send(files).is_ok() {
                    notify();
                }
            })?;
        Ok(Self {
            receiver,
            cancelled,
        })
    }
    /// The files once the scan has finished.
    pub fn try_files(&self) -> Option<Vec<PathBuf>> {
        match self.receiver.try_recv() {
            Ok(files) => Some(files),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Vec::new()),
        }
    }
}
impl Drop for FolderScan {
    fn drop(&mut self) {
        self.cancelled.store(true, Memory::Release);
    }
}

/// Replace folders with the media files inside them, in natural order. Files stay as given.
/// `cancelled` is checked throughout so closing the app never waits for a slow drive.
pub fn expand(paths: Vec<PathBuf>, cancelled: &dyn Fn() -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut visited = 0;
    for path in paths {
        if !cancelled() && path.is_dir() {
            scan(&path, 0, &mut visited, &mut out, cancelled);
        } else {
            out.push(path);
        }
    }
    out
}

fn scan(
    directory: &Path,
    depth: usize,
    visited: &mut usize,
    out: &mut Vec<PathBuf>,
    cancelled: &dyn Fn() -> bool,
) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for entry in entries.filter_map(Result::ok) {
        *visited += 1;
        if *visited > MAX_VISITED || cancelled() {
            break;
        }
        // `file_type` does not follow links, so a link cannot make the scan loop.
        match entry.file_type() {
            Ok(kind) if kind.is_file() && is_media(&entry.path()) => files.push(entry.path()),
            Ok(kind) if kind.is_dir() => folders.push(entry.path()),
            _ => {}
        }
    }
    let by_name = |a: &PathBuf, b: &PathBuf| natural_order(&name(a), &name(b));
    files.sort_by(by_name);
    folders.sort_by(by_name);
    out.append(&mut files);
    for folder in folders {
        if out.len() >= MAX_ENTRIES || depth >= MAX_DEPTH || *visited > MAX_VISITED || cancelled() {
            return;
        }
        scan(&folder, depth + 1, visited, out, cancelled);
    }
}
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

/// Compare names so that "Episode 2" comes before "Episode 10".
pub fn natural_order(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a, b);
    loop {
        let (Some(x), Some(y)) = (left.chars().next(), right.chars().next()) else {
            return left.len().cmp(&right.len()).then_with(|| a.cmp(b));
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let digits = |text: &str| {
                text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len()
            };
            let (n, m) = (digits(left), digits(right));
            let (l, r) = (
                left[..n].trim_start_matches('0'),
                right[..m].trim_start_matches('0'),
            );
            match l.len().cmp(&r.len()).then_with(|| l.cmp(r)) {
                Ordering::Equal => {}
                other => return other,
            }
            (left, right) = (&left[n..], &right[m..]);
        } else if x == y {
            (left, right) = (&left[x.len_utf8()..], &right[y.len_utf8()..]);
        } else {
            return x.cmp(&y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_expand_in_natural_order_and_files_are_kept() {
        let root = std::env::temp_dir().join(format!("hushframe-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Season 2")).unwrap();
        for file in [
            "Ep 10.mkv",
            "Ep 2.MKV",
            "notes.txt",
            "Ep 2.srt",
            "Season 2/Ep 1.mp4",
        ] {
            std::fs::write(root.join(file), b"").unwrap();
        }
        let single = PathBuf::from("missing file.xyz");
        let found = expand(vec![root.clone(), single.clone()], &|| false);
        let expected = ["Ep 2.MKV", "Ep 10.mkv", "Season 2/Ep 1.mp4"];
        assert_eq!(found[..3], expected.map(|f| root.join(f)));
        assert_eq!(found[3..], [single]);
        assert!(expand(vec![root.clone()], &|| true).len() <= 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn natural_order_handles_zeros_unicode_and_prefixes() {
        assert_eq!(natural_order("a2", "a10"), Ordering::Less);
        assert_eq!(natural_order("a02", "a2b"), Ordering::Less);
        assert_eq!(natural_order("曲1", "曲1"), Ordering::Equal);
        assert_eq!(natural_order("a", "ab"), Ordering::Less);
        assert_ne!(natural_order("a02", "a2"), Ordering::Equal);
        assert_eq!(
            natural_order("99999999999999999999", "100000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn only_unrecognized_names_need_a_folder_check() {
        assert!(!needs_expansion(Path::new("a.MP4")));
        assert!(!needs_expansion(Path::new("a.srt")));
        assert!(!needs_expansion(Path::new("a.m3u8")));
        assert!(needs_expansion(Path::new("C:/Videos")));
    }
}
