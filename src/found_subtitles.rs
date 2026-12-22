//! Subtitles downloaded for a video. They live in the app's own data folder under a fingerprint
//! of the video, so they are attached again even after it is renamed or moved.
use crate::tracks::{SUBTITLE_EXTENSIONS, is_subtitle_path};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MAX_BYTES: usize = 5 * 1024 * 1024;
const TEMPORARY: &str = "current-";
const PART: usize = 64 * 1024;

/// The fingerprint subtitle services use: file size plus the sums of its first and last 64 KB.
/// `None` for files too small to have one.
pub fn fingerprint(video: &Path) -> io::Result<Option<String>> {
    let mut file = File::open(video)?;
    let size = file.metadata()?.len();
    if size < 2 * PART as u64 {
        return Ok(None);
    }
    let mut sum = size;
    let mut part = vec![0u8; PART];
    for start in [0, size - PART as u64] {
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut part)?;
        for word in part.as_chunks::<8>().0 {
            sum = sum.wrapping_add(u64::from_le_bytes(*word));
        }
    }
    Ok(Some(format!("{sum:016x}")))
}

/// Save a download. It is found again later when `fingerprint` is given; otherwise the next save
/// or clearing history removes it.
pub fn store(
    folder: &Path,
    fingerprint: Option<&str>,
    language: &str,
    id: u64,
    name: &str,
    bytes: &[u8],
) -> io::Result<PathBuf> {
    let kind = Path::new(name)
        .extension()
        .and_then(|kind| kind.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|_| is_subtitle_path(Path::new(name)))
        .unwrap_or_else(|| "srt".into());
    std::fs::create_dir_all(folder)?;
    for path in files(folder) {
        if file_name(&path).starts_with(TEMPORARY) {
            // One still in use stays until the next time.
            let _ = std::fs::remove_file(path);
        }
    }
    let language: String = language
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == '-')
        .take(8)
        .collect();
    let start = fingerprint.map_or_else(|| TEMPORARY.to_owned(), |print| format!("{print}-"));
    let target = folder.join(format!("{start}{id}.{language}.{kind}"));
    let partial = target.with_extension("part");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, &target)?;
    Ok(target)
}

/// Whether anything is kept, so ordinary opens need not read the video twice.
pub fn any(folder: &Path) -> bool {
    files(folder)
        .iter()
        .any(|path| !file_name(path).starts_with(TEMPORARY))
}

/// Downloads kept for a video with their language, oldest first.
pub fn find(folder: &Path, fingerprint: &str) -> Vec<(PathBuf, Option<String>)> {
    let start = format!("{fingerprint}-");
    let mut found: Vec<_> = files(folder)
        .into_iter()
        .filter(|path| file_name(path).starts_with(&start) && is_subtitle_path(path))
        .map(|path| {
            let time = std::fs::metadata(&path)
                .and_then(|data| data.modified())
                .ok();
            (time, path)
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|(_, path)| {
            let language = file_name(&path)
                .split('.')
                .nth(1)
                .filter(|language| !language.is_empty())
                .map(str::to_owned);
            (path, language)
        })
        .collect()
}

/// Remove every download.
pub fn clear(folder: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for path in files(folder) {
        result = std::fs::remove_file(path).and(result);
    }
    result
}

fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
}
/// Files this module wrote; anything else in the folder is left alone.
fn files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let mut parts = file_name(path).split('.');
            let stem = parts.next().unwrap_or("");
            let id = match stem.strip_prefix(TEMPORARY) {
                Some(id) => Some(id),
                None => stem.split_once('-').and_then(|(print, id)| {
                    (print.len() == 16 && print.bytes().all(|b| b.is_ascii_hexdigit()))
                        .then_some(id)
                }),
            };
            let kind = parts.next_back().unwrap_or("");
            id.is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
                && (kind == "part" || SUBTITLE_EXTENSIONS.contains(&kind))
        })
        .collect()
}

/// Words that start the technical part of a release name.
const TECHNICAL: [&str; 24] = [
    "480p", "576p", "720p", "1080p", "1440p", "2160p", "4k", "x264", "x265", "h264", "h265",
    "hevc", "xvid", "divx", "bluray", "blu-ray", "brrip", "bdrip", "webrip", "web-dl", "web",
    "hdtv", "dvdrip", "remux",
];
/// A search text from a video's file name: `Some.Show.S01E02.720p-X.mkv` gives `Some Show S01E02`.
pub fn search_text(video: &Path) -> String {
    let stem = video
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut plain = String::new();
    let mut depth = 0u32;
    for c in stem.chars() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => {
                depth = depth.saturating_sub(1);
                plain.push(' ');
            }
            _ if depth > 0 => {}
            '.' | '_' | '(' | ')' => plain.push(' '),
            c if c.is_control() => plain.push(' '),
            c => plain.push(c),
        }
    }
    let words: Vec<&str> = plain
        .split_whitespace()
        .enumerate()
        .take_while(|(index, word)| {
            let word = word.to_ascii_lowercase();
            *index == 0
                || !TECHNICAL
                    .iter()
                    .any(|known| word == *known || word.starts_with(&format!("{known}-")))
        })
        .map(|(_, word)| word)
        .collect();
    let text = words.join(" ");
    let text = text.trim_matches(|c: char| c == '-' || c.is_whitespace());
    if text.is_empty() {
        stem
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_become_search_texts() {
        for (name, text) in [
            (
                "Some.Show.S01E02.720p.WEB-DL.x264-GRP.mkv",
                "Some Show S01E02",
            ),
            ("[Group] A Film (1999) [1080p].mp4", "A Film 1999"),
            ("Big_Film_2160p-X.mkv", "Big Film"),
            ("Webmaster.avi", "Webmaster"),
            ("720p.mkv", "720p"),
            ("[x].mkv", "[x]"),
        ] {
            assert_eq!(search_text(Path::new(name)), text, "{name}");
        }
    }

    #[test]
    fn downloads_are_found_by_content_and_cleared() {
        let root = std::env::temp_dir().join(format!("hushframe-subs-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let video = root.join("a.mkv");
        std::fs::write(&video, [1u8; 1000]).unwrap();
        assert_eq!(fingerprint(&video).unwrap(), None);
        // Each 8-byte word is 1, and there are 2 x 8192 of them, plus the size.
        let word = 1u64.to_le_bytes();
        std::fs::write(&video, word.repeat(3 * PART / 8)).unwrap();
        let print = fingerprint(&video).unwrap().unwrap();
        assert_eq!(print, format!("{:016x}", 3 * PART + 2 * PART / 8));

        let folder = root.join("Subtitles");
        assert!(!any(&folder));
        let brief = store(&folder, None, "en", 1, "x.srt", b"1").unwrap();
        assert!(!any(&folder) && find(&folder, &print).is_empty());
        let kept = store(&folder, Some(&print), "pt-br/..", 7, "../x.exe", b"1").unwrap();
        assert!(!brief.exists() && any(&folder));
        assert_eq!(kept, folder.join(format!("{print}-7.pt-br.srt")));
        assert_eq!(find(&folder, &print), [(kept, Some("pt-br".into()))]);
        std::fs::write(folder.join("mine.srt"), b"1").unwrap();
        clear(&folder).unwrap();
        assert!(!any(&folder) && folder.join("mine.srt").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
