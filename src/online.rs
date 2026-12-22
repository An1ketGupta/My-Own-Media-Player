//! Online lookups the person asks for. One thread, started by the first lookup, sends requests
//! and turns the answers into typed replies. Ordinary playback never starts it.
use crate::engine::{WebError, WebRequest, open_page, send};
use serde_json::Value;
use std::cmp::Ordering;
use std::sync::mpsc::{self, Receiver, SyncSender};

pub const DOWNLOAD_PAGE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const RELEASES: &str =
    "https://api.github.com/repos/An1ketGupta/My-Own-Media-Player/releases?per_page=20";
/// Automatic update checks are at least this far apart.
pub const UPDATE_INTERVAL: i64 = 24 * 60 * 60;
const JSON_LIMIT: usize = 4 * 1024 * 1024;
const UNEXPECTED: &str = "The service sent an answer Hushframe does not understand.";
const BUSY: &str = "The service is busy or limits requests. Try again later.";
const REFUSED: &str = "The service could not complete the request.";

#[derive(Debug)]
pub enum Job {
    CheckUpdates { automatic: bool },
    OpenDownloadPage,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Updates {
        automatic: bool,
        result: Result<Update, String>,
    },
    PageFailed,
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
    fn json(self, request: WebRequest) -> Result<(u16, Value), String> {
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
fn failure(error: &WebError) -> String {
    tracing::warn!(category = ?error, "online_request_failed");
    error.to_string()
}
/// Message for an unsuccessful answer.
fn refusal(status: u16) -> String {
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
                while let Ok(job) = inbox.recv() {
                    if let Some(reply) = perform(access, job) {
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

fn perform(access: Access, job: Job) -> Option<Reply> {
    match job {
        Job::CheckUpdates { automatic } => Some(Reply::Updates {
            automatic,
            result: check_updates(access),
        }),
        Job::OpenDownloadPage => {
            // Developer checks never open a browser.
            let opened = access.local_port.is_some() || open_page(DOWNLOAD_PAGE);
            (!opened).then_some(Reply::PageFailed)
        }
    }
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

    /// Uses the internet: `cargo test --lib -- --ignored live_`.
    #[test]
    #[ignore]
    fn live_update_check() {
        println!("{:?}", check_updates(Access::default()).unwrap());
    }
}
