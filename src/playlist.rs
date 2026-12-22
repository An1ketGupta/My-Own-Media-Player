//! Local M3U/M3U8 import and M3U8 export. Pure text handling; callers do the file I/O.
use std::path::{Component, Path, PathBuf};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 10_000;
pub const MAX_LINE_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Skip {
    TooLong,
    Url,
    NestedPlaylist,
    /// A network or device path outside the playlist's own share.
    Network,
    Invalid,
    OverLimit,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Import {
    pub entries: Vec<PathBuf>,
    /// (1-based line number, reason) for every rejected non-comment line.
    pub skipped: Vec<(usize, Skip)>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum ImportError {
    TooLarge,
    NotUtf8,
}

/// Parse UTF-8 M3U/M3U8 text. Relative entries resolve against `base` (the playlist folder).
pub fn parse(bytes: &[u8], base: &Path) -> Result<Import, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(ImportError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut import = Import::default();
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        if line.len() > MAX_LINE_BYTES {
            import.skipped.push((number, Skip::TooLong));
            continue;
        }
        let line = line.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if import.entries.len() >= MAX_ENTRIES {
            import.skipped.push((number, Skip::OverLimit));
            continue;
        }
        match entry(line, base) {
            Ok(path) => import.entries.push(path),
            Err(reason) => import.skipped.push((number, reason)),
        }
    }
    Ok(import)
}

/// Whether text is a web or other address instead of a path. A drive letter ("C:") is a path; any
/// longer scheme ("http:", "file:") is an address.
pub fn is_url(text: &str) -> bool {
    text.find(':').is_some_and(|colon| {
        colon > 1
            && text[..colon]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

fn entry(line: &str, base: &Path) -> Result<PathBuf, Skip> {
    if line.contains('\0') || line.chars().any(|c| c.is_control() && c != '\t') {
        return Err(Skip::Invalid);
    }
    if is_url(line) {
        return Err(Skip::Url);
    }
    let path = PathBuf::from(line);
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["m3u", "m3u8", "pls"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    }) {
        return Err(Skip::NestedPlaylist);
    }
    let resolved = if path.is_absolute() {
        path
    } else {
        base.join(path)
    };
    let resolved = normalize(&resolved);
    if leaves_this_computer(&resolved, base) {
        return Err(Skip::Network);
    }
    Ok(resolved)
}

/// Whether opening `path` could contact a server that the playlist file itself is not on. Windows
/// may send the person's sign-in details to such a server, so a playlist must not choose it.
/// Only drive letters and the share holding the playlist are accepted; other prefixes (device
/// paths, `\\?\GLOBALROOT`) can also reach the network. Pure text: nothing is contacted here.
fn leaves_this_computer(path: &Path, base: &Path) -> bool {
    use std::path::Prefix;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => false,
        _ => share(path).is_none_or(|wanted| share(base).as_ref() != Some(&wanted)),
    }
}

/// Server and share of a network path, comparable across its spellings.
fn share(path: &Path) -> Option<(String, String)> {
    use std::path::Prefix;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let (Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share)) = prefix.kind() else {
        return None;
    };
    let (server, share) = (server.to_str()?, share.to_str()?);
    // `//?/UNC/server` reads as a server named "?", which would hide the real one.
    if matches!(server, "" | "?" | ".") || share.is_empty() {
        return None;
    }
    Some((server.to_lowercase(), share.to_lowercase()))
}

/// Remove `.` and resolve `..` lexically without touching the filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) || !out.pop()
                {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

#[derive(Debug, Eq, PartialEq)]
pub enum ExportError {
    /// This entry cannot be represented as a playable path line.
    NotRepresentable(usize),
    TooLarge,
}

/// Write M3U8 with a header, display labels and relative paths when the entry is inside
/// `base`'s folder tree; otherwise absolute. Refuses lossy output instead of altering a path.
pub fn export(entries: &[(PathBuf, String)], base: &Path) -> Result<String, ExportError> {
    if entries.len() > MAX_ENTRIES {
        return Err(ExportError::TooLarge);
    }
    let mut out = String::from("#EXTM3U\n");
    for (index, (path, label)) in entries.iter().enumerate() {
        let path = std::path::absolute(path).map_err(|_| ExportError::NotRepresentable(index))?;
        let written = path.strip_prefix(base).unwrap_or(&path);
        let text = written
            .to_str()
            .filter(|text| !text.is_empty() && text.trim_end() == *text)
            .ok_or(ExportError::NotRepresentable(index))?;
        // An explicit relative prefix keeps the importer from treating a filename
        // as a comment or trimming its leading whitespace.
        let escaped;
        let text = if written.is_relative() {
            escaped = format!("./{text}");
            &escaped
        } else {
            text
        };
        // Network files are written for other players, although importing asks for them again.
        let readable = matches!(entry(text, base), Ok(_) | Err(Skip::Network));
        if text.len() > MAX_LINE_BYTES || !readable {
            return Err(ExportError::NotRepresentable(index));
        }
        let label: String = label.chars().filter(|c| !c.is_control()).collect();
        let metadata = format!("#EXTINF:-1,{label}");
        if metadata.len() <= MAX_LINE_BYTES {
            out.push_str(&metadata);
            out.push('\n');
        }
        out.push_str(text);
        out.push('\n');
        if out.len() > MAX_BYTES {
            return Err(ExportError::TooLarge);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_told_apart_from_paths() {
        for url in [
            "https://example.com/a.mp4",
            "RTSP://host",
            "file:///C:/a.mp4",
        ] {
            assert!(is_url(url), "{url}");
        }
        for path in [r"C:\a.mp4", "c:a.mp4", r"\\server\a b.mp4", "a.mp4", ""] {
            assert!(!is_url(path), "{path}");
        }
    }
    #[test]
    fn parses_relative_absolute_comments_and_rejections() {
        let base = Path::new("C:/Lists");
        let text = "\u{feff}#EXTM3U\r\n#EXTINF:12,Song\r\nsong one.mp3\r\n\r\n../Films/a.mkv\r\nC:/Media/b.mp4\r\nhttps://example.invalid/x.mp4\r\nfile:///C:/x.mp4\r\nother.m3u8\r\n./sub/c.flac\n";
        let import = parse(text.as_bytes(), base).unwrap();
        assert_eq!(
            import.entries,
            vec![
                PathBuf::from("C:/Lists/song one.mp3"),
                PathBuf::from("C:/Films/a.mkv"),
                PathBuf::from("C:/Media/b.mp4"),
                PathBuf::from("C:/Lists/sub/c.flac"),
            ]
        );
        assert_eq!(
            import.skipped,
            vec![(7, Skip::Url), (8, Skip::Url), (9, Skip::NestedPlaylist)]
        );
    }

    #[cfg(windows)]
    #[test]
    fn network_paths_are_skipped_unless_the_playlist_is_on_that_share() {
        let kinds = |lines: &[&str], base: &str| {
            let import = parse(lines.join("\n").as_bytes(), Path::new(base)).unwrap();
            assert!(
                import
                    .skipped
                    .iter()
                    .all(|(_, skip)| *skip == Skip::Network)
            );
            (import.entries.len(), import.skipped.len())
        };
        let outside = [
            r"\\evil\share\a.mp4",
            "//evil/share/a.mp4",
            r"\/evil\share/a.mp4",
            r"\\?\UNC\evil\share\a.mp4",
            "//?/UNC/evil/share/a.mp4",
            r"\\.\UNC\evil\share\a.mp4",
            r"\\?\GLOBALROOT\Device\Mup\evil\share\a.mp4",
            r"\\evil@SSL\DavWWWRoot\a.mp4",
            r"\\127.0.0.1\c$\a.mp4",
            r"\\nas\other\a.mp4",
        ];
        for base in ["C:/Lists", r"\\nas\films\lists", "//?/UNC/nas/films"] {
            assert_eq!(kinds(&outside, base), (0, outside.len()), "{base}");
        }
        let same = [
            r"\\NAS\Films\a.mp4",
            "//nas/films/a.mp4",
            r"\\?\UNC\nas\films\a.mp4",
            "a.mp4",
            r"..\b.mp4",
            r"C:\Media\c.mp4",
            r"\\?\C:\Media\c.mp4",
        ];
        for base in [r"\\nas\films\lists", r"\\?\UNC\nas\films\lists"] {
            assert_eq!(kinds(&same, base), (same.len(), 0), "{base}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn network_files_can_still_be_exported() {
        let entries = [(PathBuf::from(r"\\nas\films\a.mp4"), String::new())];
        let text = export(&entries, Path::new("C:/Lists")).unwrap();
        assert!(text.contains(r"\\nas\films\a.mp4"));
    }

    #[test]
    fn limits_and_encoding_are_enforced() {
        let base = Path::new("D:/");
        assert_eq!(
            parse(&vec![b'a'; MAX_BYTES + 1], base),
            Err(ImportError::TooLarge)
        );
        assert_eq!(parse(&[0xff, 0xfe, b'a'], base), Err(ImportError::NotUtf8));
        let long = format!("{}\nok.mp3\n", "x".repeat(MAX_LINE_BYTES + 1));
        let import = parse(long.as_bytes(), base).unwrap();
        assert_eq!(import.skipped, vec![(1, Skip::TooLong)]);
        assert_eq!(import.entries.len(), 1);
        let many = "a.mp3\n".repeat(MAX_ENTRIES + 2);
        let import = parse(many.as_bytes(), base).unwrap();
        assert_eq!(import.entries.len(), MAX_ENTRIES);
        assert_eq!(import.skipped.len(), 2);
        assert!(import.skipped.iter().all(|(_, s)| *s == Skip::OverLimit));
        let control = parse("bad\u{7}name.mp3\n".as_bytes(), base).unwrap();
        assert_eq!(control.skipped, vec![(1, Skip::Invalid)]);
    }

    #[test]
    fn export_round_trips_relative_and_absolute_paths() {
        let base = Path::new("C:/Lists");
        let entries = vec![
            (PathBuf::from("C:/Lists/sub/a b.mp3"), "A\nB".to_string()),
            (PathBuf::from("D:/Other/हिन्दी.mkv"), "Film".to_string()),
        ];
        let text = export(&entries, base).unwrap();
        assert!(text.starts_with("#EXTM3U\n#EXTINF:-1,AB\n"));
        let back = parse(text.as_bytes(), base).unwrap();
        assert_eq!(
            back.entries,
            vec![
                PathBuf::from("C:/Lists/sub/a b.mp3"),
                PathBuf::from("D:/Other/हिन्दी.mkv")
            ]
        );
        assert!(back.skipped.is_empty());
    }

    #[test]
    fn export_preserves_comment_like_filenames() {
        let base = std::env::current_dir().unwrap();
        let filename = Path::new("# live recording.mp3");
        let path = base.join(filename);
        let text = export(&[(filename.into(), "Recording".into())], &base).unwrap();
        let imported = parse(text.as_bytes(), &base).unwrap();
        assert_eq!(imported.entries, [path]);
        assert!(imported.skipped.is_empty());
    }

    #[test]
    fn export_refuses_playlists_too_large_to_import() {
        let base = std::env::current_dir().unwrap();
        let entry = (base.join("a".repeat(250)).join("song.mp3"), String::new());
        assert_eq!(
            export(&vec![entry; MAX_ENTRIES], &base),
            Err(ExportError::TooLarge)
        );
    }

    #[cfg(windows)]
    #[test]
    fn export_refuses_paths_that_are_not_valid_unicode() {
        use std::os::windows::ffi::OsStringExt;
        let odd = PathBuf::from(std::ffi::OsString::from_wide(&[
            b'C' as u16,
            b':' as u16,
            0xd800,
        ]));
        assert_eq!(
            export(&[(odd, "x".into())], Path::new("C:/")),
            Err(ExportError::NotRepresentable(0))
        );
    }
}
