//! Updates from the public GitHub releases, asked without signing in: the release list, the download and its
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
    /// GitHub allows only so many anonymous questions an hour.
    Busy,
    Network(String),
    Answer(String),
    Checksum,
}

/// A GET.
pub struct Request<'a> {
    pub url: &'a str,
    pub headers: &'a [(&'a str, String)],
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

/// Sends, following redirects by hand: each one has to stay on GitHub.
fn fetch(http: &dyn Http, url: &str, accept: &str, limit: u64, out: &mut dyn Write) -> Result<u16, Error> {
    let mut url = url.to_string();
    for _ in 0..5 {
        if !allowed(&url) {
            return Err(Error::Answer(format!("address not allowed: {}", host_of(&url).unwrap_or("?"))));
        }
        let headers = [("User-Agent", "WinApril".to_string()), ("Accept", accept.to_string())];
        let mut answer = Vec::new();
        // a large download goes straight to its file; a redirect has no body worth keeping
        let response = if limit > MAX_TEXT {
            http.send(&Request { url: &url, headers: &headers }, &mut Capped { out: &mut *out, left: limit })
        } else {
            http.send(&Request { url: &url, headers: &headers }, &mut Capped { out: &mut answer, left: MAX_TEXT })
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
        403 | 429 => Err(Error::Busy),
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
    /// Bytes of the installer, to show how far the download is; 0 = not told.
    size: u64,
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
                size: r["assets"].as_array()?.iter().find(|a| a["name"] == INSTALLER)?["size"].as_u64().unwrap_or(0),
                checksum: asset(CHECKSUM)?,
                version,
            })
        })
        .filter(|r| r.version > current)
        .max_by(|a, b| a.version.cmp(&b.version));
    Ok(best.filter(|r| Version::parse(skipped).as_ref() != Some(&r.version)))
}

/// Asks GitHub for the newest release.
pub fn check(http: &dyn Http, current: &str, skipped: &str) -> Result<Option<Release>, Error> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=30");
    let mut body = Vec::new();
    status(fetch(http, &url, "application/vnd.github+json", MAX_TEXT, &mut body)?)?;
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

/// Tells how much of the file has arrived, once per percent.
struct Counted<'a> {
    out: &'a mut dyn Write,
    done: u64,
    size: u64,
    percent: u64,
    progress: &'a dyn Fn(u8),
}

impl Write for Counted<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.out.write_all(data)?;
        self.done += data.len() as u64;
        if let Some(percent) = (self.done * 100).checked_div(self.size).map(|p| p.min(100))
            && percent != self.percent
        {
            self.percent = percent;
            (self.progress)(percent as u8);
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// Downloads the installer to `target` and returns the hash it was checked against. Nothing is left at
/// `target` unless the hash matched.
pub fn download(http: &dyn Http, release: &Release, target: &Path, progress: &dyn Fn(u8)) -> Result<String, Error> {
    let disk = |e: std::io::Error| Error::Network(e.to_string());
    let _ = std::fs::remove_file(target);
    let mut sums = Vec::new();
    status(fetch(http, &release.checksum, "application/octet-stream", 4096, &mut sums)?)?;
    let expected = expected_hash(&String::from_utf8_lossy(&sums)).ok_or(Error::Checksum)?;
    let partial = target.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&partial).map_err(disk)?;
        let mut counted = Counted { out: &mut file, done: 0, size: release.size, percent: 0, progress };
        status(fetch(http, &release.installer, "application/octet-stream", MAX_INSTALLER, &mut counted)?)?;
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
