//! Online lookups the person asks for. One thread, started by the first lookup, sends requests
//! and turns the answers into typed replies. Ordinary playback never starts it.
use crate::artwork::{self, ArtQuery};
use crate::controller::Generation;
use crate::engine::{WebError, WebRequest, open_page, send};
use crate::opensubtitles::{ACCOUNT_PAGE, Account, Client, Downloaded, Found};
use serde_json::Value;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

pub const DOWNLOAD_PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const RELEASES: &str =
    "https://api.github.com/repos/An1ketGupta/My-Own-Media-Player/releases?per_page=20";
/// Automatic update checks are at least this far apart.
pub const UPDATE_INTERVAL: i64 = 24 * 60 * 60;
const JSON_LIMIT: usize = 4 * 1024 * 1024;
pub(crate) const UNEXPECTED: &str = "The service sent an answer Hushframe does not understand.";
const BUSY: &str = "The service is busy or limits requests. Try again later.";
const REFUSED: &str = "The service could not complete the request.";

#[derive(Debug)]
pub enum Job {
    CheckUpdates {
        automatic: bool,
    },
    OpenDownloadPage,
    FindArt {
        generation: Generation,
        query: ArtQuery,
        folder: PathBuf,
        /// Remember the picture for the next time.
        keep: bool,
    },
    OpenAccountPage,
    /// Report the saved subtitle account.
    SubtitleAccount,
    SaveSubtitleAccount(Account),
    ForgetSubtitleAccount,
    FindSubtitles {
        text: String,
        languages: Vec<String>,
        video: Option<PathBuf>,
    },
    DownloadSubtitles {
        generation: Generation,
        found: Found,
        video: PathBuf,
        folder: PathBuf,
        /// Attach the subtitles again when this video opens later.
        keep: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Updates {
        automatic: bool,
        result: Result<Update, String>,
    },
    PageFailed,
    /// `None` when the services know no cover.
    Art {
        generation: Generation,
        result: Result<Option<PathBuf>, String>,
    },
    SubtitleAccount {
        user: Option<String>,
        /// Whether Windows stored or removed the account as asked.
        saved: bool,
    },
    Subtitles(Result<Vec<Found>, String>),
    Downloaded {
        generation: Generation,
        result: Result<Downloaded, String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Available(String),
    Current,
    /// Nothing is published yet.
    None,
}

/// How to reach the services. Developer checks replace every service with a local server.
#[derive(Clone, Copy, Debug, Default)]
pub struct Access {
    pub local_port: Option<u16>,
}
impl Access {
    /// Address to use for a service's address.
    fn url(self, url: &str) -> String {
        match self.local_port {
            None => url.to_owned(),
            Some(port) => format!(
                "http://127.0.0.1:{port}/{}",
                url.strip_prefix("https://").unwrap_or_default()
            ),
        }
    }
    pub(crate) fn json(self, request: WebRequest) -> Result<(u16, Value), String> {
        let answer = send(&WebRequest {
            url: self.url(&request.url),
            limit: JSON_LIMIT,
            local_port: self.local_port,
            ..request
        })
        .map_err(|error| failure(&error))?;
        let value = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
        Ok((answer.status, value))
    }
}
pub(crate) fn failure(error: &WebError) -> String {
    tracing::warn!(category = ?error, "online_request_failed");
    error.to_string()
}
/// Message for an unsuccessful answer.
pub(crate) fn refusal(status: u16) -> String {
    tracing::warn!(status, "online_request_refused");
    if status == 429 || status >= 500 {
        BUSY
    } else {
        REFUSED
    }
    .into()
}

pub struct Online {
    jobs: SyncSender<Job>,
    replies: Receiver<Reply>,
}
impl Online {
    pub fn start(access: Access, notify: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (jobs, inbox) = mpsc::sync_channel::<Job>(8);
        let (outbox, replies) = mpsc::sync_channel(16);
        // Not joined on exit: a slow service must not hold the window open.
        std::thread::Builder::new()
            .name("online".into())
            .spawn(move || {
                let mut last_search = None;
                let mut subtitles = Client::new(access);
                while let Ok(job) = inbox.recv() {
                    if let Some(reply) = perform(access, job, &mut last_search, &mut subtitles) {
                        if outbox.send(reply).is_err() {
                            return;
                        }
                        notify();
                    }
                }
            })?;
        Ok(Self { jobs, replies })
    }
    /// Returns false when too many lookups are waiting.
    pub fn send(&self, job: Job) -> bool {
        self.jobs.try_send(job).is_ok()
    }
    pub fn reply(&self) -> Option<Reply> {
        self.replies.try_recv().ok()
    }
}

fn perform(
    access: Access,
    job: Job,
    last_search: &mut Option<Instant>,
    subtitles: &mut Client,
) -> Option<Reply> {
    // Developer checks never open a browser.
    let open = |page| {
        let opened = access.local_port.is_some() || open_page(page);
        (!opened).then_some(Reply::PageFailed)
    };
    match job {
        Job::CheckUpdates { automatic } => Some(Reply::Updates {
            automatic,
            result: check_updates(access),
        }),
        Job::OpenDownloadPage => open(DOWNLOAD_PAGE),
        Job::OpenAccountPage => open(ACCOUNT_PAGE),
        Job::SubtitleAccount => Some(Reply::SubtitleAccount {
            user: subtitles.user(),
            saved: true,
        }),
        Job::SaveSubtitleAccount(account) => {
            let saved = subtitles.save(account);
            let user = subtitles.user();
            Some(Reply::SubtitleAccount { user, saved })
        }
        Job::ForgetSubtitleAccount => {
            let saved = subtitles.forget();
            Some(Reply::SubtitleAccount { user: None, saved })
        }
        Job::FindSubtitles {
            text,
            languages,
            video,
        } => Some(Reply::Subtitles(subtitles.search(
            &text,
            &languages,
            video.as_deref(),
        ))),
        Job::DownloadSubtitles {
            generation,
            found,
            video,
            folder,
            keep,
        } => Some(Reply::Downloaded {
            generation,
            result: subtitles.download(&found, &video, &folder, keep),
        }),
        Job::FindArt {
            generation,
            query,
            folder,
            keep,
        } => {
            // MusicBrainz allows one request per second.
            if let Some(last) = *last_search {
                std::thread::sleep(Duration::from_millis(1100).saturating_sub(last.elapsed()));
            }
            let result = find_art(access, &query, &folder, keep);
            *last_search = Some(Instant::now());
            Some(Reply::Art { generation, result })
        }
    }
}

/// Percent-encode a query value.
pub(crate) fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Search MusicBrainz for the album, then ask the Cover Art Archive for its front cover.
fn find_art(
    access: Access,
    query: &ArtQuery,
    folder: &Path,
    keep: bool,
) -> Result<Option<PathBuf>, String> {
    // Quoted phrases of the service's search language.
    let phrase = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
    let kind = if query.is_album {
        "release"
    } else {
        "recording"
    };
    let search = format!(
        "{kind}:{} AND artist:{}",
        phrase(&query.name),
        phrase(&query.artist)
    );
    let request = WebRequest {
        url: format!(
            "https://musicbrainz.org/ws/2/{kind}/?query={}&fmt=json&limit=10",
            encode(&search)
        ),
        headers: vec![("Accept", "application/json".into())],
        ..WebRequest::default()
    };
    let (mut status, mut value) = access.json(request.clone())?;
    // The service answers 503 while it is busy and asks clients to wait a second or more.
    for wait in [2, 4] {
        if status != 503 {
            break;
        }
        std::thread::sleep(Duration::from_secs(wait));
        (status, value) = access.json(request.clone())?;
    }
    if status != 200 {
        return Err(refusal(status));
    }
    for group in album_groups(&value, kind).ok_or(UNEXPECTED)? {
        let answer = send(&WebRequest {
            url: access.url(&format!(
                "https://coverartarchive.org/release-group/{group}/front-500"
            )),
            follow: true,
            limit: artwork::MAX_BYTES,
            local_port: access.local_port,
            ..WebRequest::default()
        })
        .map_err(|error| failure(&error))?;
        match answer.status {
            200 => {
                return artwork::store(folder, query, &answer.body, keep)
                    .map(Some)
                    .map_err(|error| {
                        if error.kind() == std::io::ErrorKind::InvalidData {
                            UNEXPECTED.into()
                        } else {
                            "The cover picture could not be saved.".into()
                        }
                    });
            }
            404 => {}
            other => return Err(refusal(other)),
        }
    }
    Ok(None)
}

/// Identifiers of the best matching albums, at most three.
fn album_groups(value: &Value, kind: &str) -> Option<Vec<String>> {
    let mut groups = Vec::new();
    for found in value[format!("{kind}s")].as_array()? {
        let sure = found["score"].as_u64().is_some_and(|score| score >= 85);
        let releases = match kind {
            "release" => std::slice::from_ref(found),
            _ => found["releases"].as_array().map_or(&[][..], Vec::as_slice),
        };
        for release in releases.iter().filter(|_| sure) {
            if let Some(id) = release["release-group"]["id"].as_str()
                && id.len() == 36
                && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                && !groups.iter().any(|known| known == id)
            {
                groups.push(id.to_owned());
            }
        }
    }
    groups.truncate(3);
    Some(groups)
}

fn check_updates(access: Access) -> Result<Update, String> {
    let (status, value) = access.json(WebRequest {
        url: RELEASES.into(),
        headers: vec![("Accept", "application/vnd.github+json".into())],
        follow: true,
        ..WebRequest::default()
    })?;
    match status {
        200 => newest_release(&value, env!("CARGO_PKG_VERSION")).ok_or_else(|| UNEXPECTED.into()),
        404 => Ok(Update::None),
        // GitHub answers 403 when too many requests came from one address.
        403 => Err(BUSY.into()),
        other => Err(refusal(other)),
    }
}

/// Compare published versions with this one. Test versions count only for test versions.
fn newest_release(releases: &Value, current: &str) -> Option<Update> {
    let current = Version::parse(current)?;
    let newest = releases
        .as_array()?
        .iter()
        .filter(|release| release["draft"].as_bool() != Some(true))
        .filter_map(|release| {
            let version = Version::parse(release["tag_name"].as_str()?)?;
            let test = release["prerelease"].as_bool() == Some(true) || !version.pre.is_empty();
            (!test || !current.pre.is_empty()).then_some(version)
        })
        .max();
    Some(match newest {
        None => Update::None,
        Some(version) if version > current => Update::Available(version.text()),
        Some(_) => Update::Current,
    })
}

/// A version such as `1.2.0` or `v1.2.0-beta.1`, ordered as semantic versioning defines.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Version {
    numbers: [u32; 3],
    pre: Vec<String>,
}
impl Version {
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        if text.len() > 64 {
            return None;
        }
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, pre.split('.').map(str::to_owned).collect()),
            None => (text, Vec::new()),
        };
        let valid = |part: &String| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        if !pre.iter().all(valid) {
            return None;
        }
        let numbers: Vec<u32> = core
            .split('.')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        Some(Self {
            numbers: numbers.try_into().ok()?,
            pre,
        })
    }
    fn text(&self) -> String {
        let [major, minor, patch] = self.numbers;
        let mut text = format!("{major}.{minor}.{patch}");
        if !self.pre.is_empty() {
            text.push('-');
            text.push_str(&self.pre.join("."));
        }
        text
    }
}
impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => return Ordering::Equal,
                (true, false) => return Ordering::Greater,
                (false, true) => return Ordering::Less,
                (false, false) => {}
            }
            for (a, b) in self.pre.iter().zip(&other.pre) {
                let order = match (a.parse::<u64>(), b.parse::<u64>()) {
                    (Ok(a), Ok(b)) => a.cmp(&b),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => a.cmp(b),
                };
                if order != Ordering::Equal {
                    return order;
                }
            }
            self.pre.len().cmp(&other.pre.len())
        })
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions_follow_semantic_ordering() {
        let ordered = [
            "0.1.0-alpha",
            "0.1.0-alpha.1",
            "0.1.0-alpha.beta",
            "0.1.0-beta.2",
            "0.1.0-beta.11",
            "0.1.0-rc.1",
            "0.1.0",
            "0.1.1",
            "0.10.0",
            "1.0.0",
        ];
        for pair in ordered.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|text| Version::parse(text).unwrap());
            assert!(a < b, "{pair:?}");
        }
        assert_eq!(Version::parse("v1.2.3+build").unwrap().text(), "1.2.3");
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-",
            "latest",
            "1.2.3-a b",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_suitable_releases_are_offered() {
        let releases = json!([
            {"tag_name": "nightly"},
            {"tag_name": "v9.0.0", "draft": true},
            {"tag_name": "v0.3.0-beta.1", "prerelease": true},
            {"tag_name": "v0.2.0", "prerelease": false},
        ]);
        let found = |current| newest_release(&releases, current).unwrap();
        assert_eq!(found("0.1.0"), Update::Available("0.2.0".into()));
        assert_eq!(
            found("0.1.0-alpha.1"),
            Update::Available("0.3.0-beta.1".into())
        );
        assert_eq!(found("0.2.0"), Update::Current);
        assert_eq!(newest_release(&json!([]), "0.1.0"), Some(Update::None));
        assert_eq!(newest_release(&json!({"message": "x"}), "0.1.0"), None);
    }

    #[test]
    fn the_download_page_belongs_to_the_checked_project() {
        let project = DOWNLOAD_PAGE
            .strip_prefix("https://github.com/")
            .and_then(|rest| rest.strip_suffix("/releases"))
            .unwrap();
        assert!(RELEASES.contains(&format!("/repos/{project}/releases")));
    }

    #[test]
    fn only_sure_matches_with_valid_identifiers_are_used() {
        let id = |n: u32| format!("00000000-0000-0000-0000-{n:012}");
        let release = |n, score| json!({"score": score, "release-group": {"id": id(n)}});
        let found = json!({"releases": [
            release(1, 100), release(1, 100), release(2, 40),
            {"score": 100, "release-group": {"id": "../../secret"}}, {"score": 100},
            release(3, 90), release(4, 90), release(5, 90),
        ]});
        assert_eq!(
            album_groups(&found, "release"),
            Some(vec![id(1), id(3), id(4)])
        );
        let found =
            json!({"recordings": [{"score": 99, "releases": [release(7, 0)]}, {"score": 99}]});
        assert_eq!(album_groups(&found, "recording"), Some(vec![id(7)]));
        assert_eq!(album_groups(&json!({"error": "x"}), "release"), None);
        assert_eq!(encode("a\"b é&"), "a%22b%20%C3%A9%26");
    }

    /// Uses the internet.
    #[test]
    #[ignore]
    fn live_cover_search() {
        let folder = std::env::temp_dir().join(format!("hushframe-live-{}", std::process::id()));
        let query = ArtQuery::new("The Beatles", "Abbey Road", "").unwrap();
        let found = find_art(Access::default(), &query, &folder, true)
            .unwrap()
            .unwrap();
        println!("{} bytes", std::fs::metadata(&found).unwrap().len());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Uses the internet: `cargo test --lib -- --ignored live_`.
    #[test]
    #[ignore]
    fn live_update_check() {
        println!("{:?}", check_updates(Access::default()).unwrap());
    }
}
