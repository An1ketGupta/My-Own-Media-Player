//! Cover pictures for audio files that contain none: images beside the file and pictures found
//! online, which are kept in the app's own data folder.
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Accepted size of one picture.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Entries inspected beside a file.
const SCAN_LIMIT: usize = 4096;
/// Pictures kept; the oldest go first.
const KEEP: usize = 500;
/// Names of cover images beside audio files, best first.
const NAMES: [&str; 5] = ["cover", "front", "folder", "album", "albumart"];
/// Names pictures that must not outlive the session's use of them.
const TEMPORARY: &str = "current-";

/// What is known about a file without a cover.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtQuery {
    pub artist: String,
    /// Album, or the title of a file without one.
    pub name: String,
    pub is_album: bool,
}
impl ArtQuery {
    /// `None` without an artist and an album or title: a search would only guess.
    pub fn new(artist: &str, album: &str, title: &str) -> Option<Self> {
        let clean = |text: &str| -> String {
            let text: String = text
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .take(200)
                .collect();
            text.trim().to_owned()
        };
        let (artist, album, title) = (clean(artist), clean(album), clean(title));
        let is_album = !album.is_empty();
        let name = if is_album { album } else { title };
        (!artist.is_empty() && !name.is_empty()).then_some(Self {
            artist,
            name,
            is_album,
        })
    }
    /// File name stem that identifies this album or title without spelling it out.
    pub fn key(&self) -> String {
        let text = format!(
            "{}\0{}\0{}",
            self.artist.to_lowercase(),
            self.name.to_lowercase(),
            self.is_album
        );
        let digest = Sha256::digest(text.as_bytes());
        digest[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// `jpg` or `png`, judged by content.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else {
        None
    }
}

/// The best cover image in the file's own folder.
pub fn folder_image(media: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(media.parent()?).ok()?;
    entries
        .take(SCAN_LIMIT)
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let extension = path.extension()?.to_str()?.to_ascii_lowercase();
            let name = path.file_stem()?.to_str()?.to_ascii_lowercase();
            let rank = NAMES.iter().position(|known| *known == name)?;
            (matches!(extension.as_str(), "jpg" | "jpeg" | "png") && path.is_file())
                .then_some((rank, path))
        })
        .min()
        .map(|(_, path)| path)
}

/// A picture found earlier.
pub fn cached(folder: &Path, query: &ArtQuery) -> Option<PathBuf> {
    ["jpg", "png"]
        .iter()
        .map(|kind| folder.join(format!("{}.{kind}", query.key())))
        .find(|path| path.is_file())
}

/// Save a downloaded picture. With `keep` it is found again later; otherwise the next save or
/// clearing history removes it.
pub fn store(folder: &Path, query: &ArtQuery, bytes: &[u8], keep: bool) -> io::Result<PathBuf> {
    let kind = image_type(bytes)
        .filter(|_| bytes.len() <= MAX_BYTES)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    std::fs::create_dir_all(folder)?;
    let mut kept = Vec::new();
    for path in pictures(folder) {
        if name(&path).starts_with(TEMPORARY) {
            // One still in use stays until the next time.
            let _ = std::fs::remove_file(&path);
        } else {
            let age = std::fs::metadata(&path).and_then(|data| data.modified());
            kept.push((age.unwrap_or(SystemTime::UNIX_EPOCH), path));
        }
    }
    kept.sort();
    for (_, path) in kept.iter().take((kept.len() + 1).saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(path);
    }
    let prefix = if keep { "" } else { TEMPORARY };
    let target = folder.join(format!("{prefix}{}.{kind}", query.key()));
    let partial = target.with_extension("part");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, &target)?;
    Ok(target)
}

/// Remove every stored picture.
pub fn clear(folder: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for path in pictures(folder) {
        // Keep going, so one picture in use does not protect the others.
        result = std::fs::remove_file(path).and(result);
    }
    result
}

fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
}
/// Files this module wrote; anything else in the folder is left alone.
fn pictures(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let stem = stem.strip_prefix(TEMPORARY).unwrap_or(stem);
            let kind = path.extension().and_then(|s| s.to_str());
            stem.len() == 32
                && stem.bytes().all(|b| b.is_ascii_hexdigit())
                && matches!(kind, Some("jpg" | "png" | "part"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2];

    #[test]
    fn queries_need_an_artist_and_a_name() {
        assert_eq!(ArtQuery::new("", "Album", "Title"), None);
        assert_eq!(ArtQuery::new("Artist", " ", ""), None);
        let album = ArtQuery::new(" Artist\n", "Album", "Title").unwrap();
        assert_eq!(
            (album.artist.as_str(), album.name.as_str()),
            ("Artist", "Album")
        );
        assert_eq!(
            album.key(),
            ArtQuery::new("ARTIST", "album", "").unwrap().key()
        );
        assert_ne!(
            album.key(),
            ArtQuery::new("Artist", "", "Album").unwrap().key()
        );
    }

    #[test]
    fn pictures_are_found_kept_and_cleared() {
        let root = std::env::temp_dir().join(format!("hushframe-art-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let song = root.join("song.flac");
        assert_eq!(folder_image(&song), None);
        for name in ["Folder.JPG", "Cover.png", "cover.txt"] {
            std::fs::write(root.join(name), JPEG).unwrap();
        }
        assert_eq!(folder_image(&song), Some(root.join("Cover.png")));

        let store_in = root.join("Artwork");
        let query = ArtQuery::new("Artist", "Album", "").unwrap();
        assert!(store(&store_in, &query, b"<html>", true).is_err());
        let brief = store(&store_in, &query, JPEG, false).unwrap();
        assert_eq!(cached(&store_in, &query), None);
        let kept = store(&store_in, &query, JPEG, true).unwrap();
        assert!(!brief.exists() && kept.extension().unwrap() == "jpg");
        assert_eq!(cached(&store_in, &query), Some(kept));
        std::fs::write(store_in.join("mine.jpg"), JPEG).unwrap();
        clear(&store_in).unwrap();
        assert_eq!(cached(&store_in, &query), None);
        assert!(store_in.join("mine.jpg").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
