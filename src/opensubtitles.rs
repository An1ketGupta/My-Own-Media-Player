//! Subtitle search on OpenSubtitles.com. The service allows a few downloads a day without an
//! account; a person can sign in for more. Everything here runs on the lookup thread.
use crate::engine::{
    Credential, WebRequest, read_credential, remove_credential, send, write_credential,
};
use crate::found_subtitles as store;
use crate::online::{Access, UNEXPECTED, encode, failure, refusal};
use crate::tracks::language_matches;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const HOST: &str = "api.opensubtitles.com";
/// Accounts with a subscription are sent to this server after signing in.
const VIP_HOST: &str = "vip-api.opensubtitles.com";
const CREDENTIAL: &str = "Velour: OpenSubtitles.com";
/// Where an account was kept under the app's earlier name.
const EARLIER_CREDENTIAL: &str = "Hushframe: OpenSubtitles.com";
/// Where the credit the service asks for leads, and where people create an account.
pub const WEBSITE: &str = "https://www.opensubtitles.com";
/// The project's key, built in by build.rs. It names the app and is not a secret.
const APP_KEY: Option<&str> = option_env!("VELOUR_OPENSUBTITLES_KEY");
const KEY_REFUSED: &str =
    "OpenSubtitles did not accept Velour. A newer version of Velour may fix this.";
const SIGN_IN_REFUSED: &str =
    "OpenSubtitles did not accept your user name or password. Enter them again.";
const LIMIT_REACHED: &str = "You reached today's download limit of your OpenSubtitles account.";
pub const LIMIT_WITHOUT_ACCOUNT: &str = "You used today's downloads without an account. Sign in with a free OpenSubtitles.com account to download more.";

/// Whether this build can use the service.
pub fn available() -> bool {
    APP_KEY.is_some()
}

#[derive(Clone, Default, PartialEq)]
pub struct Account {
    pub user: String,
    pub password: String,
}
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Account(hidden)")
    }
}
impl Account {
    /// Both parts, in a form that can be sent.
    pub fn complete(&self) -> bool {
        [&self.user, &self.password].iter().all(|part| {
            !part.is_empty() && part.len() <= 512 && !part.chars().any(char::is_control)
        })
    }
}

/// The saved account. One kept under the app's earlier name is stored again under the current one.
fn saved_credential() -> Option<Credential> {
    read_credential(CREDENTIAL).or_else(|| {
        let earlier = read_credential(EARLIER_CREDENTIAL)?;
        if write_credential(CREDENTIAL, &earlier) {
            remove_credential(EARLIER_CREDENTIAL);
        }
        Some(earlier)
    })
}

/// One subtitle offered by the service.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: u64,
    pub release: String,
    pub language: String,
    pub downloads: u64,
    /// Made for exactly this video file.
    pub exact: bool,
    pub machine_translated: bool,
    pub hearing_impaired: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Downloaded {
    pub path: PathBuf,
    /// Downloads left today.
    pub remaining: Option<u64>,
}

pub struct Client {
    access: Access,
    account: Option<Account>,
    loaded: bool,
    /// Sign-in and the server it belongs to; kept in memory only.
    session: Option<(String, &'static str)>,
}
impl Client {
    pub fn new(access: Access) -> Self {
        Self {
            access,
            account: None,
            loaded: false,
            session: None,
        }
    }
    /// User name of the saved account.
    pub fn user(&mut self) -> Option<String> {
        self.account().map(|account| account.user.clone())
    }
    fn account(&mut self) -> Option<&Account> {
        // Developer checks never touch the person's saved account.
        if !self.loaded && self.access.local_port.is_none() {
            self.account = saved_credential().and_then(|saved| {
                let account = Account {
                    user: saved.user,
                    password: saved.secret,
                };
                account.complete().then_some(account)
            });
        }
        self.loaded = true;
        self.account.as_ref()
    }
    /// Returns false when Windows did not store the account; it still works until exit.
    pub fn save(&mut self, account: Account) -> bool {
        let credential = Credential {
            user: account.user.clone(),
            secret: account.password.clone(),
        };
        self.session = None;
        self.loaded = true;
        self.account = Some(account);
        self.access.local_port.is_some() || write_credential(CREDENTIAL, &credential)
    }
    pub fn forget(&mut self) -> bool {
        self.session = None;
        self.loaded = true;
        self.account = None;
        self.access.local_port.is_some()
            || [CREDENTIAL, EARLIER_CREDENTIAL]
                .into_iter()
                .all(|name| remove_credential(name) || read_credential(name).is_none())
    }

    fn request(&self, host: &str, path: &str, token: Option<&str>) -> WebRequest {
        let key = match self.access.local_port {
            Some(_) => "test-key",
            None => APP_KEY.unwrap_or_default(),
        };
        let mut headers = vec![
            ("Accept", "application/json".into()),
            ("Api-Key", key.into()),
        ];
        if let Some(token) = token {
            headers.push(("Authorization", format!("Bearer {token}")));
        }
        WebRequest {
            url: format!("https://{host}/api/v1/{path}"),
            headers,
            ..WebRequest::default()
        }
    }

    pub fn search(
        &mut self,
        text: &str,
        languages: &[String],
        video: Option<&Path>,
    ) -> Result<Vec<Found>, String> {
        let print = video.and_then(|video| store::fingerprint(video).ok().flatten());
        let path = search_path(text, languages, print.as_deref());
        let (status, value) = self.access.json(self.request(HOST, &path, None))?;
        match status {
            200 => results(&value).ok_or_else(|| UNEXPECTED.into()),
            401 | 403 => Err(KEY_REFUSED.into()),
            other => Err(refusal(other)),
        }
    }

    fn sign_in(&mut self, account: &Account) -> Result<(String, &'static str), String> {
        if let Some(session) = &self.session {
            return Ok(session.clone());
        }
        let body = json!({"username": account.user, "password": account.password});
        let mut request = self.request(HOST, "login", None);
        request
            .headers
            .push(("Content-Type", "application/json".into()));
        request.body = Some(body.to_string().into_bytes());
        let (status, value) = self.access.json(request)?;
        match status {
            200 => {
                let token = value["token"]
                    .as_str()
                    .filter(|token| !token.is_empty() && !token.chars().any(char::is_control))
                    .ok_or(UNEXPECTED)?;
                let host = match value["base_url"].as_str() {
                    Some(host) if host.contains(VIP_HOST) => VIP_HOST,
                    _ => HOST,
                };
                let session = (token.to_owned(), host);
                self.session = Some(session.clone());
                Ok(session)
            }
            400 | 401 => Err(SIGN_IN_REFUSED.into()),
            403 => Err(KEY_REFUSED.into()),
            other => Err(refusal(other)),
        }
    }

    /// Fetch one subtitle and save it in `folder`. With `keep` it belongs to the video from now on.
    pub fn download(
        &mut self,
        found: &Found,
        video: &Path,
        folder: &Path,
        keep: bool,
    ) -> Result<Downloaded, String> {
        let account = self.account().cloned();
        let mut renewed = false;
        let (status, value) = loop {
            let session = match &account {
                Some(account) => Some(self.sign_in(account)?),
                None => None,
            };
            let (token, host) = match &session {
                Some((token, host)) => (Some(token.as_str()), *host),
                None => (None, HOST),
            };
            let mut request = self.request(host, "download", token);
            request
                .headers
                .push(("Content-Type", "application/json".into()));
            request.body = Some(json!({"file_id": found.id}).to_string().into_bytes());
            let answer = self.access.json(request)?;
            // A sign-in expires after a day.
            if answer.0 == 401 && account.is_some() && !renewed {
                self.session = None;
                renewed = true;
                continue;
            }
            break answer;
        };
        match status {
            200 => {}
            401 | 406 if account.is_none() => return Err(LIMIT_WITHOUT_ACCOUNT.into()),
            401 => return Err(SIGN_IN_REFUSED.into()),
            403 => return Err(KEY_REFUSED.into()),
            406 => return Err(LIMIT_REACHED.into()),
            other => return Err(refusal(other)),
        }
        // The link needs no sign-in, so none is sent to the server it names.
        let answer = send(&WebRequest {
            url: value["link"].as_str().ok_or(UNEXPECTED)?.to_owned(),
            follow: true,
            limit: store::MAX_BYTES,
            local_port: self.access.local_port,
            ..WebRequest::default()
        })
        .map_err(|error| failure(&error))?;
        if answer.status != 200 {
            return Err(refusal(answer.status));
        }
        if !looks_like_subtitles(&answer.body) {
            return Err(UNEXPECTED.into());
        }
        let print = match keep {
            true => store::fingerprint(video).ok().flatten(),
            false => None,
        };
        let path = store::store(
            folder,
            print.as_deref(),
            &found.language,
            found.id,
            value["file_name"].as_str().unwrap_or(""),
            &answer.body,
        )
        .map_err(|_| "The subtitles could not be saved.")?;
        Ok(Downloaded {
            path,
            remaining: value["remaining"].as_u64(),
        })
    }
}

/// The service redirects unless parameters are lowercase and in alphabetical order.
fn search_path(text: &str, languages: &[String], print: Option<&str>) -> String {
    let mut languages: Vec<String> = languages.iter().map(|code| service_code(code)).collect();
    languages.sort();
    languages.dedup();
    let mut parts = Vec::new();
    if !languages.is_empty() {
        parts.push(format!("languages={}", languages.join(",")));
    }
    if let Some(print) = print {
        parts.push(format!("moviehash={print}"));
    }
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| encode(&word.to_lowercase()))
        .collect();
    parts.push(format!("query={}", words.join("+")));
    format!("subtitles?{}", parts.join("&"))
}

/// The service uses two-letter codes; settings may hold three-letter ones.
fn service_code(code: &str) -> String {
    let code = code.to_ascii_lowercase();
    if code.len() != 3 {
        return code;
    }
    (b'a'..=b'z')
        .flat_map(|a| (b'a'..=b'z').map(move |b| format!("{}{}", a as char, b as char)))
        .find(|short| language_matches(short, &code))
        .unwrap_or(code)
}

fn results(value: &Value) -> Option<Vec<Found>> {
    let clean = |text: &str| -> String {
        text.chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect::<String>()
            .trim()
            .to_owned()
    };
    let mut found: Vec<Found> = value["data"]
        .as_array()?
        .iter()
        .take(100)
        .filter_map(|entry| {
            let entry = &entry["attributes"];
            let flag = |name: &str| entry[name].as_bool() == Some(true);
            // Entries in several parts cannot be used with one video file.
            let [file] = entry["files"].as_array()?.as_slice() else {
                return None;
            };
            let release = [&entry["release"], &file["file_name"]]
                .iter()
                .filter_map(|name| name.as_str().map(clean))
                .find(|name| !name.is_empty())
                .unwrap_or_else(|| crate::i18n::tr("Unnamed").into());
            Some(Found {
                id: file["file_id"].as_u64()?,
                release,
                language: clean(entry["language"].as_str()?),
                downloads: entry["download_count"].as_u64().unwrap_or(0),
                exact: flag("moviehash_match"),
                machine_translated: flag("machine_translated") || flag("ai_translated"),
                hearing_impaired: flag("hearing_impaired"),
            })
        })
        .collect();
    found.sort_by_key(|f| {
        (
            !f.exact,
            f.machine_translated,
            std::cmp::Reverse(f.downloads),
        )
    });
    Some(found)
}

/// Reject web pages and binary data served in place of subtitles.
fn looks_like_subtitles(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    let wide = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
    !start.is_empty()
        && !start.starts_with("<!doctype")
        && !start.starts_with("<html")
        && (wide || !start.contains('\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_use_the_order_and_codes_the_service_expects() {
        let languages = ["pt-BR", "eng", "en"].map(str::to_owned);
        assert_eq!(
            search_path("Some  Show é&x", &languages, Some("00ff")),
            "subtitles?languages=en,pt-br&moviehash=00ff&query=some+show+%C3%A9%26x"
        );
        assert_eq!(search_path("a", &[], None), "subtitles?query=a");
    }

    #[test]
    fn exact_matches_come_first_and_odd_entries_are_left_out() {
        let entry = |id: u64, exact, machine, downloads| {
            json!({"attributes": {"language": "en", "release": "R", "download_count": downloads,
                "moviehash_match": exact, "machine_translated": machine, "files": [{"file_id": id}]}})
        };
        let answer = json!({"data": [
            entry(1, false, true, 900), entry(2, false, false, 10), entry(3, true, false, 1),
            {"attributes": {"language": "en", "files": []}}, {"attributes": null}, entry(4, false, false, 20),
            {"attributes": {"language": "en", "files": [{"file_id": 8}, {"file_id": 9}]}},
        ]});
        let order: Vec<u64> = results(&answer).unwrap().iter().map(|f| f.id).collect();
        assert_eq!(order, [3, 4, 2, 1]);
        assert_eq!(results(&json!({"errors": []})), None);
    }

    #[test]
    fn accounts_are_checked_and_never_printed() {
        let account = |password: &str| Account {
            user: "someone".into(),
            password: password.into(),
        };
        assert!(account("pass word").complete());
        assert!(!account("").complete() && !account("a\r\nb").complete());
        assert!(!format!("{:?}", account("abc")).contains("abc"));
        assert!(looks_like_subtitles("\u{feff}1\n00:00:01,000".as_bytes()));
        assert!(!looks_like_subtitles(b"  <!DOCTYPE html>") && !looks_like_subtitles(b"PK\0\0"));
    }

    /// Uses the internet, the built-in key and one of the day's downloads. Never signs in.
    #[test]
    #[ignore]
    fn live_subtitle_search_and_download() {
        assert!(APP_KEY.is_some(), "This build has no key");
        let folder = std::env::temp_dir().join(format!("velour-subs-{}", std::process::id()));
        let mut client = Client::new(Access::default());
        client.loaded = true; // The person's saved account is not read.
        let found = client
            .search(
                "Night of the Living Dead 1968",
                &["en".into(), "es".into()],
                None,
            )
            .unwrap();
        println!("{} results", found.len());
        let first = found.first().expect("a result");
        let saved = client
            .download(first, Path::new("no such video.mp4"), &folder, false)
            .unwrap();
        let text = std::fs::read_to_string(&saved.path).unwrap();
        println!(
            "{} timed lines, {:?} left today",
            text.matches("-->").count(),
            saved.remaining
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
