//! Updates from the private GitHub releases: sign-in (device flow), the release list, the download and its
//! SHA-256 check. Everything speaks through [`Http`], so it is tested with made-up answers.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::Path,
    time::{Duration, SystemTime},
};

pub const REPOSITORY: &str = "hptprobook/Winrust-custom";
pub const INSTALLER: &str = "WinApril-Setup-x64.exe";
pub const CHECKSUM: &str = "WinApril-Setup-x64.exe.sha256";
pub const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_INSTALLER: u64 = 500 * 1024 * 1024;
const MAX_TEXT: u64 = 4 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Error {
    /// The token is missing, expired or withdrawn.
    SignIn,
    /// Signed in, but the repository cannot be seen.
    NoAccess,
    Network(String),
    Answer(String),
    Checksum,
}

pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(&'a str, String)],
    pub body: &'a str,
}

pub struct Response {
    pub status: u16,
    pub location: Option<String>,
}

/// One request; redirects are not followed. The body of the answer goes to `out`.
pub trait Http {
    fn send(&self, request: &Request, out: &mut dyn Write) -> Result<Response, String>;
}

fn host_of(url: &str) -> Option<&str> {
    let host = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    (!host.contains(['@', ':', '\\'])).then_some(host)
}

/// Only GitHub is ever talked to.
fn allowed(url: &str) -> bool {
    host_of(url).is_some_and(|h| h == "api.github.com" || h == "github.com" || h.ends_with(".githubusercontent.com"))
}

/// Stops an endless or oversized answer.
struct Capped<'a> {
    out: &'a mut dyn Write,
    left: u64,
}

impl Write for Capped<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.left = self.left.checked_sub(data.len() as u64).ok_or_else(|| std::io::Error::other("too large"))?;
        self.out.write_all(data)?;
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// Sends, following redirects by hand: the token never leaves the host it was meant for.
#[allow(clippy::too_many_arguments)]
fn fetch(http: &dyn Http, method: &str, url: &str, accept: &str, token: Option<&str>, body: &str, limit: u64, out: &mut dyn Write) -> Result<u16, Error> {
    let first = host_of(url).map(str::to_string);
    let mut url = url.to_string();
    for _ in 0..5 {
        if !allowed(&url) {
            return Err(Error::Answer(format!("address not allowed: {}", host_of(&url).unwrap_or("?"))));
        }
        let mut headers = vec![("User-Agent", "WinApril".to_string()), ("Accept", accept.to_string())];
        if let Some(token) = token.filter(|_| host_of(&url) == first.as_deref()) {
            headers.push(("Authorization", format!("Bearer {token}")));
        }
        if !body.is_empty() {
            headers.push(("Content-Type", "application/x-www-form-urlencoded".into()));
        }
        let mut answer = Vec::new();
        let mut capped = Capped { out: &mut answer, left: MAX_TEXT };
        // a large download goes straight to its file; a redirect has no body worth keeping
        let response = if limit > MAX_TEXT {
            let mut capped = Capped { out: &mut *out, left: limit };
            http.send(&Request { method, url: &url, headers: &headers, body }, &mut capped)
        } else {
            http.send(&Request { method, url: &url, headers: &headers, body }, &mut capped)
        }
        .map_err(Error::Network)?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            url = response.location.ok_or_else(|| Error::Answer("redirect without an address".into()))?;
            continue;
        }
        if limit <= MAX_TEXT && (200..300).contains(&response.status) {
            if answer.len() as u64 > limit {
                return Err(Error::Answer("answer too large".into()));
            }
            out.write_all(&answer).map_err(|e| Error::Network(e.to_string()))?;
        }
        return Ok(response.status);
    }
    Err(Error::Answer("too many redirects".into()))
}

fn status(code: u16) -> Result<(), Error> {
    match code {
        200..300 => Ok(()),
        401 => Err(Error::SignIn),
        403 | 404 => Err(Error::NoAccess),
        _ => Err(Error::Answer(format!("HTTP {code}"))),
    }
}

/// `major.minor.patch[-pre]`, ordered the semantic-versioning way.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let text = text.split('+').next()?;
        let (core, pre) = text.split_once('-').map_or((text, None), |(c, p)| (c, Some(p)));
        let mut parts = core.split('.');
        let mut numbers = [0; 3];
        for (i, number) in numbers.iter_mut().enumerate() {
            match parts.next() {
                Some(part) => *number = part.parse().ok()?,
                None if i > 0 => {}
                None => return None,
            }
        }
        let pre: Vec<String> = pre.map(|p| p.split('.').map(str::to_string).collect()).unwrap_or_default();
        let plain = |s: &String| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        (parts.next().is_none() && pre.iter().all(plain)).then_some(Version { core: numbers, pre })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [a, b, c] = self.core;
        write!(f, "{a}.{b}.{c}")?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let order = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(a), Ok(b)) => a.cmp(&b),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        _ => a.cmp(b),
                    };
                    if order != Ordering::Equal {
                        return order;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Release {
    pub version: Version,
    pub prerelease: bool,
    pub notes: String,
    /// The release page, for the full notes.
    pub page: String,
    installer: String,
    checksum: String,
}

/// The newest release above `current` that carries both files, unless the user skipped that version.
/// Pre-releases count; drafts do not.
pub fn pick(json: &str, current: &str, skipped: &str) -> Result<Option<Release>, Error> {
    let list: Value = serde_json::from_str(json).map_err(|e| Error::Answer(e.to_string()))?;
    let list = list.as_array().ok_or_else(|| Error::Answer("no release list".into()))?;
    let current = Version::parse(current).ok_or_else(|| Error::Answer("own version".into()))?;
    let prefix = format!("https://api.github.com/repos/{REPOSITORY}/releases/assets/");
    let best = list
        .iter()
        .filter(|r| r["draft"] != Value::Bool(true))
        .filter_map(|r| {
            let version = Version::parse(r["tag_name"].as_str()?)?;
            let asset = |name: &str| {
                r["assets"].as_array()?.iter().find(|a| a["name"] == name)?["url"].as_str().filter(|u| u.starts_with(&prefix)).map(str::to_string)
            };
            Some(Release {
                prerelease: r["prerelease"] == Value::Bool(true),
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                page: r["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).unwrap_or_default().to_string(),
                installer: asset(INSTALLER)?,
                checksum: asset(CHECKSUM)?,
                version,
            })
        })
        .filter(|r| r.version > current)
        .max_by(|a, b| a.version.cmp(&b.version));
    Ok(best.filter(|r| Version::parse(skipped).as_ref() != Some(&r.version)))
}

/// Asks GitHub for the newest release.
pub fn check(http: &dyn Http, token: &str, current: &str, skipped: &str) -> Result<Option<Release>, Error> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=30");
    let mut body = Vec::new();
    status(fetch(http, "GET", &url, "application/vnd.github+json", Some(token), "", MAX_TEXT, &mut body)?)?;
    pick(&String::from_utf8_lossy(&body), current, skipped)
}

/// The hash `sha256sum` wrote for the installer.
pub fn expected_hash(sums: &str) -> Option<String> {
    sums.trim_start_matches('\u{feff}').lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let named = name.trim().trim_start_matches('*') == INSTALLER;
        (named && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

/// Ok only when everything `source` holds has the expected hash.
pub fn verify(source: &mut dyn Read, expected: &str) -> Result<(), Error> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hash.update(&buffer[..n]),
            Err(_) => return Err(Error::Checksum),
        }
    }
    let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual == expected { Ok(()) } else { Err(Error::Checksum) }
}

/// Downloads the installer to `target` and returns the hash it was checked against. Nothing is left at
/// `target` unless the hash matched.
pub fn download(http: &dyn Http, token: &str, release: &Release, target: &Path) -> Result<String, Error> {
    let disk = |e: std::io::Error| Error::Network(e.to_string());
    let _ = std::fs::remove_file(target);
    let mut sums = Vec::new();
    status(fetch(http, "GET", &release.checksum, "application/octet-stream", Some(token), "", 4096, &mut sums)?)?;
    let expected = expected_hash(&String::from_utf8_lossy(&sums)).ok_or(Error::Checksum)?;
    let partial = target.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&partial).map_err(disk)?;
        status(fetch(http, "GET", &release.installer, "application/octet-stream", Some(token), "", MAX_INSTALLER, &mut file)?)?;
        file.sync_all().map_err(disk)?;
        drop(file);
        verify(&mut std::fs::File::open(&partial).map_err(disk)?, &expected)?;
        std::fs::rename(&partial, target).map_err(disk)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result.map(|()| expected)
}

/// A check is owed at the start and then a day after the last one (also after sleep or a clock change).
pub fn due(last: Option<SystemTime>, now: SystemTime) -> bool {
    last.is_none_or(|last| now.duration_since(last).map_or(true, |age| age >= INTERVAL))
}

/// What a sign-in gave. GitHub App user tokens expire and are renewed with `refresh`.
#[derive(Clone, PartialEq, Eq)]
pub struct Token {
    pub access: String,
    pub refresh: String,
    /// Seconds since 1970; 0 = does not expire.
    pub expires_at: u64,
}

impl Token {
    pub fn text(&self) -> String {
        format!("{}\n{}\n{}\n", self.access, self.refresh, self.expires_at)
    }
    pub fn parse(text: &str) -> Option<Token> {
        let mut lines = text.lines();
        let access = lines.next().filter(|a| !a.is_empty())?.to_string();
        let refresh = lines.next()?.to_string();
        Some(Token { access, refresh, expires_at: lines.next()?.parse().ok()? })
    }
    pub fn expired(&self, now: u64) -> bool {
        self.expires_at != 0 && now + 60 >= self.expires_at
    }
}

/// A client ID is public, but it goes into a request body: only its own characters.
pub fn client_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

fn encode(value: &str) -> String {
    value.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn form(http: &dyn Http, url: &str, fields: &[(&str, &str)]) -> Result<Value, Error> {
    let body = fields.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&");
    let mut answer = Vec::new();
    let code = fetch(http, "POST", url, "application/json", None, &body, MAX_TEXT, &mut answer)?;
    if !(200..300).contains(&code) {
        return Err(Error::Answer(format!("HTTP {code} (client ID?)")));
    }
    serde_json::from_slice(&answer).map_err(|e| Error::Answer(e.to_string()))
}

/// What the user types on GitHub's page.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeviceCode {
    device_code: String,
    pub user_code: String,
    pub url: String,
    pub expires_in: u64,
    pub interval: u64,
}

pub fn device_start(http: &dyn Http, client_id: &str) -> Result<DeviceCode, Error> {
    // no `scope`: a GitHub App's permissions (Contents: read) are the whole grant
    let v = form(http, "https://github.com/login/device/code", &[("client_id", client_id)])?;
    let text = |k: &str| v[k].as_str().map(str::to_string).ok_or_else(|| Error::Answer(v["error"].as_str().unwrap_or(k).to_string()));
    let url = text("verification_uri")?;
    if !url.starts_with("https://github.com/") {
        return Err(Error::Answer("verification address".into()));
    }
    Ok(DeviceCode { device_code: text("device_code")?, user_code: text("user_code")?, url, expires_in: v["expires_in"].as_u64().unwrap_or(900), interval: v["interval"].as_u64().unwrap_or(5).max(1) })
}

#[derive(PartialEq, Eq)]
pub enum Poll {
    Pending,
    /// Ask less often from now on.
    SlowDown,
    Done(Token),
}

fn token(v: &Value, now: u64) -> Result<Token, Error> {
    let access = v["access_token"].as_str().filter(|a| !a.is_empty() && !a.contains(char::is_whitespace));
    Ok(Token {
        access: access.ok_or(Error::SignIn)?.to_string(),
        refresh: v["refresh_token"].as_str().unwrap_or_default().to_string(),
        expires_at: v["expires_in"].as_u64().map_or(0, |s| now + s),
    })
}

pub fn device_poll(http: &dyn Http, client_id: &str, code: &DeviceCode, now: u64) -> Result<Poll, Error> {
    let fields = [("client_id", client_id), ("device_code", code.device_code.as_str()), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
    let v = form(http, "https://github.com/login/oauth/access_token", &fields)?;
    match v["error"].as_str() {
        None => token(&v, now).map(Poll::Done),
        Some("authorization_pending") => Ok(Poll::Pending),
        Some("slow_down") => Ok(Poll::SlowDown),
        Some(error) => Err(Error::Answer(error.to_string())),
    }
}

/// A device-flow token is renewed without any client secret.
pub fn refresh(http: &dyn Http, client_id: &str, old: &Token, now: u64) -> Result<Token, Error> {
    if old.refresh.is_empty() {
        return Err(Error::SignIn);
    }
    let fields = [("client_id", client_id), ("grant_type", "refresh_token"), ("refresh_token", old.refresh.as_str())];
    token(&form(http, "https://github.com/login/oauth/access_token", &fields)?, now)
}

/// Release notes as short plain lines for the panel.
pub fn lines(notes: &str, width: usize, most: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in notes.lines() {
        let raw = raw.trim().trim_start_matches('#').trim().replace("**", "");
        if raw.is_empty() {
            continue;
        }
        let mut line = String::new();
        for word in raw.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() + 1 > width {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.extend(word.chars().take(width));
        }
        out.push(line);
        if out.len() > most {
            break;
        }
    }
    if out.len() > most {
        out.truncate(most);
        if let Some(last) = out.last_mut() {
            last.push_str(" …");
        }
    }
    out
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
