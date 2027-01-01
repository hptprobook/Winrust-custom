//! A single desktop worker owns transfers. Native messaging only edits the queue and starts the app.
pub mod bar;
pub mod bridge;
mod media;
pub mod names;
pub mod native;
mod odm;
pub mod seen;
pub mod session;
mod timeline;
mod transfer;
pub mod video;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;
fn fingerprint(url: &str) -> String {
    format!("{:x}", Sha256::digest(url.as_bytes()))
}
/// Seconds since 1970, for the times the detail page shows.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
/// May this link be kept after the download? Signed and one-time links are not.
fn stable(u: &Url) -> bool {
    !u.query_pairs().any(|(k, v)| {
        let k = k.to_ascii_lowercase();
        matches!(k.as_str(), "token" | "sig" | "signature" | "expires" | "expiry" | "exp" | "key" | "auth" | "policy" | "hmac" | "jwt" | "hash" | "se" | "sp" | "sv" | "st" | "e" | "h" | "sid" | "pwd")
            || ["secret", "passw", "session"].iter().any(|w| k.contains(w))
            || k.starts_with("x-amz-")
            || k.starts_with("x-goog-")
            || k.ends_with("token")
            || v.len() >= 32
    })
}
fn discard_url(j: &mut Job) {
    j.session.clear();
    if !j.url.starts_with("sha256:") {
        j.url = format!("sha256:{}", fingerprint(&j.url));
    }
}
fn safe_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    regular(path)
}
fn regular(path: &Path) -> Result<()> {
    let m = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if m.is_symlink() {
        return Err(bad());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(bad());
        }
    }
    Ok(())
}
type Result<T> = io::Result<T>;
fn bad() -> io::Error {
    io::Error::other("invalid")
}
fn valid(s: &str) -> Result<Url> {
    if s.len() > 8192 || s.chars().any(|c| c.is_control() || c == '\\') {
        return Err(bad());
    }
    let mut u = Url::parse(s).map_err(|_| bad())?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.host().is_none()
    {
        return Err(bad());
    }
    u.set_fragment(None);
    Ok(u)
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum Status {
    Queued,
    Running,
    Paused,
    Done,
    Cancelled,
    Failed,
    Unsupported,
    Muxer,
    Choose,
    /// Taken from the browser but not yet confirmed that the browser stopped its own copy.
    Held,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    request: String,
    url: String,
    pub name: String,
    pub status: Status,
    pub qualities: Vec<String>,
    pub choice: usize,
    pub selected: bool,
    /// Where the file goes; empty = WinApril's private folder, as in 0.6.0.
    #[serde(default)]
    pub dir: String,
    /// The name came from the browser or was typed, not guessed from the link.
    #[serde(default)]
    named: bool,
    #[serde(default)]
    browser: bool,
    /// Why it failed, as a short code.
    #[serde(default)]
    pub error: String,
    /// The browser's sign-in for this link, sealed (`session.rs`); empty for a public one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    session: String,
    /// For a video page: the quality yt-dlp is asked for. Empty for a plain file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub video: String,
    /// The quality to use if a pasted link turns out to be a page.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    preset: String,
    /// An address worth showing and keeping: the page, or a link that is not signed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub link: String,
    /// `link` is what was downloaded, so it can be downloaded again.
    #[serde(default)]
    pub reload: bool,
    /// Where it came from: a host name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
    /// The finished file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub finished: u64,
    /// Goes into the folder for its kind inside `dir`.
    #[serde(default)]
    sort: bool,
    /// What yt-dlp said when it failed, without addresses.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}
impl Job {
    fn probe() -> Job {
        let mut q = Queue::default();
        let _ = q.add_with("https://example.invalid/v.mpd", "", Add::default());
        q.jobs.remove(0)
    }
}
#[derive(Default, Clone, Copy)]
struct Add<'a> {
    destination: Option<&'a Path>,
    name: Option<&'a str>,
    browser: bool,
    held: bool,
    session: Option<&'a str>,
    /// Hand the address to yt-dlp at this quality; empty = decide from the address.
    video: &'a str,
    /// The page a file link was found on.
    page: Option<&'a str>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub limit: u32,
    /// The folder the user chose for new downloads; empty = `Downloads\WinApril`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// New files are not sorted into a folder for their kind.
    #[serde(default)]
    pub flat: bool,
    /// Quality of a video when none was picked; empty = best.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quality: String,
    /// The highest id ever given, so a removed job's id and part folder are not taken again.
    #[serde(default)]
    last: u64,
}
impl Queue {
    /// A link asked for inside WinApril.
    fn add(&mut self, s: &str, request: &str) -> Result<u64> {
        let destination = default_destination();
        self.add_with(
            s,
            request,
            Add {
                destination: destination.as_deref(),
                ..Add::default()
            },
        )
    }
    fn find(&self, request: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.request == request)
    }
    pub fn quality(&self) -> &'static str {
        video::QUALITIES.iter().find(|q| **q == self.quality).copied().unwrap_or("best")
    }
    fn pending(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| !matches!(j.status, Status::Done | Status::Cancelled))
            .count()
    }
    fn add_with(&mut self, s: &str, request: &str, options: Add) -> Result<u64> {
        let u = valid(s)?;
        if !request.is_empty()
            && let Some(j) = self.jobs.iter().find(|j| j.request == request)
        {
            return if j.url == u.as_str() || j.url == format!("sha256:{}", fingerprint(u.as_str()))
            {
                Ok(j.id)
            } else {
                Err(bad())
            };
        }
        // a pasted address of a video site is a video page
        let video = if !options.video.is_empty() {
            options.video
        } else if !options.browser && video::platform(&u) {
            self.quality()
        } else {
            ""
        }
        .to_owned();
        // Avoid a second transfer after a lost native reply followed by manual paste.
        if let Some(j) = self.jobs.iter().find(|j| {
            j.url == u.as_str()
                && j.video == video
                && matches!(j.status, Status::Queued | Status::Running | Status::Held)
                && (request.is_empty() || options.browser)
        }) {
            return Ok(j.id);
        }
        let id = self
            .jobs
            .last()
            .map_or(0, |j| j.id)
            .max(self.last)
            .checked_add(1)
            .ok_or_else(bad)?;
        // the user's own folder replaces the usual one, never the private one of the 0.6.0 way
        let dir = match options.destination {
            Some(_) if !self.folder.is_empty() => self.folder.clone(),
            usual => usual.and_then(Path::to_str).unwrap_or_default().to_owned(),
        };
        let site = u.host_str().map_or("", |h| h.strip_prefix("www.").unwrap_or(h)).to_owned();
        let name = if !video.is_empty() {
            let title = options.name.map(str::trim).filter(|t| !t.is_empty()).map_or_else(|| format!("{site} video"), str::to_owned);
            let ext = if video == "mp3" { "mp3" } else { "mp4" };
            names::sanitize(&format!("{}.{ext}", title.replace(['/', '\\'], " ")))
        } else if dir.is_empty() {
            format!("{id}-{}", safe_name(&u))
        } else {
            let hint = options
                .name
                .map_or_else(|| names::from_url(&u), str::to_owned);
            let mut name = names::sanitize(&hint);
            if matches!(extension(&u).as_str(), "m3u8" | "mpd") {
                let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
                name = format!("{stem}.mkv");
            } else if names::dangerous(&name) {
                // saved, but not as something Windows would run
                name.push_str(".bin");
            }
            name
        };
        let (link, reload) = if !video.is_empty() || stable(&u) {
            (u.to_string(), true)
        } else {
            let page = options.page.and_then(|p| valid(p).ok()).filter(stable);
            (page.map(String::from).unwrap_or_default(), false)
        };
        let sort = !self.flat && !dir.is_empty();
        self.last = id;
        self.jobs.push(Job {
            id,
            request: request.into(),
            url: u.into(),
            name,
            status: if options.held {
                Status::Held
            } else {
                Status::Queued
            },
            qualities: vec![],
            choice: 0,
            selected: false,
            dir,
            named: options.name.is_some(),
            browser: options.browser,
            error: String::new(),
            session: options.session.unwrap_or_default().into(),
            video,
            preset: self.quality().into(),
            link,
            reload,
            site,
            file: String::new(),
            size: 0,
            added: now(),
            finished: 0,
            sort,
            detail: String::new(),
        });
        Ok(id)
    }
}
fn safe_name(u: &Url) -> String {
    let leaf = u.path().rsplit('/').next().unwrap_or("");
    let stem: String = leaf
        .split('.')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
        .take(32)
        .collect();
    let ext = match extension(u).as_str() {
        "m3u8" | "mpd" => "mkv".into(),
        e if matches!(
            e,
            "mp4" | "webm" | "zip" | "pdf" | "png" | "jpg" | "txt" | "7z" | "mkv" | "iso"
        ) =>
        {
            e.to_owned()
        }
        _ => "bin".into(),
    };
    format!("{stem}.{ext}")
}
fn extension(u: &Url) -> String {
    u.path()
        .rsplit_once('.')
        .map_or(String::new(), |(_, x)| x.to_ascii_lowercase())
}
pub fn root() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(bad)?).join("WinApril/Downloads"))
}
/// `Downloads\WinApril` of the signed-in user. `None` off Windows or when Windows cannot say.
pub fn default_destination() -> Option<PathBuf> {
    #[cfg(windows)]
    // SAFETY: the returned string is read to its NUL and released once
    unsafe {
        use windows_sys::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
        };
        let mut raw = std::ptr::null_mut();
        let done = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut raw);
        let mut path = None;
        if done >= 0 && !raw.is_null() {
            let len = (0..32768).take_while(|&i| *raw.add(i) != 0).count();
            path = String::from_utf16(std::slice::from_raw_parts(raw, len)).ok();
        }
        CoTaskMemFree(raw.cast());
        path.map(|p| PathBuf::from(p).join("WinApril"))
    }
    #[cfg(not(windows))]
    None
}
fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(bad)?)?;
    f.write_all(data)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
fn edit<T>(dir: &Path, f: impl FnOnce(&mut Queue) -> Result<T>) -> Result<T> {
    safe_dir(dir)?;
    regular(&dir.join("queue.lock"))?;
    regular(&dir.join("queue.json"))?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("queue.lock"))?;
    lock.lock()?;
    let path = dir.join("queue.json");
    let mut q: Queue = match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Queue::default(),
        Err(e) => return Err(e),
    };
    if q.jobs.windows(2).any(|pair| pair[0].id >= pair[1].id)
        || !matches!(q.limit, 0 | 256 | 1024 | 4096)
    {
        return Err(bad());
    }
    let before = serde_json::to_vec(&q)?;
    let value = f(&mut q)?;
    let after = serde_json::to_vec(&q)?;
    if before != after {
        atomic(&path, &after)?
    }
    Ok(value)
}
#[derive(Default, Clone)]
pub struct View {
    pub queue: Queue,
    pub offset: usize,
    pub bytes: u64,
    pub total: u64,
    pub speed: u64,
    pub error: bool,
    /// `Some` while the page shows the browser integration instead of the queue.
    pub browser: Option<BrowserView>,
    /// The transfers running now.
    pub live: Vec<Live>,
    /// The job whose detail page is shown.
    pub detail: Option<u64>,
    /// The download settings page is shown.
    pub options: bool,
    /// 0 = every kind, else one more than the index in `names::CATEGORIES`.
    pub filter: usize,
    /// The link of the shown job has just been copied.
    pub copied: bool,
    /// The usual folder, `Downloads\WinApril`, for the settings page.
    pub folder: String,
    /// The yt-dlp release in use; `None` until the video tools are there.
    pub tools: Option<String>,
}
impl View {
    /// Does the job belong to the kind the list is filtered by?
    pub fn shows(&self, j: &Job) -> bool {
        self.filter == 0 || names::category(&j.name) + 1 == self.filter
    }
}
#[derive(Default, Clone)]
pub struct Live {
    pub id: u64,
    pub bytes: u64,
    pub total: u64,
    pub speed: u64,
    /// `video::STAGE_TOOLS`, `video::STAGE_JOIN` or 0.
    pub stage: u8,
    /// The title yt-dlp found, once it has one.
    pub name: String,
}
#[derive(Default, Clone)]
pub struct BrowserView {
    pub states: [bridge::State; 2],
    pub seen: [Option<seen::Seen>; 2],
    /// Result of the last "check connection" press.
    pub check: Option<bool>,
    /// The folder to pick in "Load unpacked".
    pub folder: String,
    /// The folder path has just been copied.
    pub copied: bool,
}
static VIEW: LazyLock<Mutex<View>> = LazyLock::new(Default::default);
pub fn view() -> View {
    VIEW.lock().unwrap().clone()
}
/// What the browser tab shows now; `None` returns to the queue.
pub fn set_browser(view: Option<BrowserView>) {
    VIEW.lock().unwrap().browser = view;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Paste,
    Folder,
    Limit,
    Page(bool),
    Toggle(u64),
    Cancel(u64),
    Quality(u64),
    /// Show the browser integration (`true`) or the queue.
    Browser(bool),
    Connect(bridge::Browser),
    Disconnect(bridge::Browser),
    Check,
    ExtensionFolder,
    CopyPath,
    /// The folder of files saved by 0.6.0.
    OldFolder,
    /// Show one job's detail page (`Some`) or the queue.
    Detail(Option<u64>),
    /// Show the download settings (`true`) or the queue.
    Options(bool),
    /// Filter the list by kind; see `View::filter`.
    Filter(usize),
    /// The default video quality, an index into `video::QUALITIES`.
    VideoQuality(usize),
    /// Turn sorting into folders on or off.
    Sort,
    ChooseFolder,
    DefaultFolder,
    OpenFile(u64),
    ShowFile(u64),
    CopyLink(u64),
    /// Open the job's address in the browser, for what only a browser can fetch.
    OpenLink(u64),
    /// Download the job's link again.
    Reload(u64),
    /// Take the job out of the list; its file stays.
    Remove(u64),
    /// Move the file to the Recycle Bin, after asking, and take the job out of the list.
    DeleteFile(u64),
}
struct Progress {
    stop: AtomicBool,
    bytes: AtomicU64,
    total: AtomicU64,
    /// Shared by all transfers, so the limit is for them together.
    limit: Arc<odm::SpeedLimiter>,
    /// This transfer's share of the limit, for yt-dlp, which holds it itself.
    rate: u32,
    stage: AtomicU8,
    name: Mutex<String>,
}
impl Progress {
    fn new(limit: u32) -> Self {
        Self::shared(Arc::new(odm::SpeedLimiter::new(limit)), limit)
    }
    fn shared(limit: Arc<odm::SpeedLimiter>, rate: u32) -> Self {
        Self {
            stop: false.into(),
            bytes: 0.into(),
            total: 0.into(),
            limit,
            rate,
            stage: 0.into(),
            name: Mutex::default(),
        }
    }
    fn check(&self) -> Result<()> {
        if self.stop.load(Relaxed) {
            Err(io::Error::other("stopped"))
        } else {
            Ok(())
        }
    }
}
/// Downloads run side by side, this many at most.
const PARALLEL: usize = 3;
static ACTIVE: Mutex<Vec<(u64, Arc<Progress>)>> = Mutex::new(Vec::new());
static LIMITER: LazyLock<Arc<odm::SpeedLimiter>> = LazyLock::new(|| Arc::new(odm::SpeedLimiter::new(0)));
/// Names of the files finished since the window last asked, for its notice.
static FINISHED: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn finished() -> Vec<String> {
    std::mem::take(&mut FINISHED.lock().unwrap())
}
fn running(id: u64) -> Option<Arc<Progress>> {
    ACTIVE.lock().unwrap().iter().find(|a| a.0 == id).map(|a| a.1.clone())
}
/// The file of a finished job. Jobs from before 0.10.0 did not record it.
pub fn file_of(j: &Job) -> Option<PathBuf> {
    if j.status != Status::Done {
        None
    } else if !j.file.is_empty() {
        Some(j.file.clone().into())
    } else if j.name.contains(['/', '\\', ':']) {
        None
    } else if j.dir.is_empty() {
        root().ok().map(|dir| dir.join("files").join(&j.name))
    } else {
        Some(Path::new(&j.dir).join(&j.name))
    }
}
/// The user's download folder; `None` returns to `Downloads\WinApril`.
pub fn set_folder(folder: Option<&Path>) -> std::result::Result<(), ()> {
    let folder = match folder {
        Some(f) if f.is_absolute() => f.to_str().ok_or(())?.to_owned(),
        Some(_) => return Err(()),
        None => String::new(),
    };
    let dir = root().map_err(drop)?;
    edit(&dir, |q| {
        q.folder = folder;
        VIEW.lock().unwrap().queue = q.clone();
        Ok(())
    })
    .map_err(drop)
}
/// For the actions the window does itself.
/// The shown job's link is on the clipboard.
pub fn set_copied(copied: bool) {
    VIEW.lock().unwrap().copied = copied;
}
pub fn set_error(error: bool) {
    VIEW.lock().unwrap().error = error;
}
pub fn action(a: Action, input: Option<String>) {
    let result = root().and_then(|dir| apply(&dir, a, input));
    VIEW.lock().unwrap().error = result.is_err();
}
/// Queues one link asked for inside WinApril. `Ok` only when it is saved in the queue; a link that
/// already waits or runs is not added again.
pub fn enqueue(url: &str) -> std::result::Result<(), ()> {
    let dir = root().map_err(drop)?;
    enqueue_in(&dir, url).map_err(drop)
}
fn enqueue_in(dir: &Path, url: &str) -> Result<()> {
    edit(dir, |q| {
        q.add(url.trim(), "")?;
        let mut view = VIEW.lock().unwrap();
        view.queue = q.clone();
        view.offset = 0;
        Ok(())
    })
}
fn apply(dir: &Path, a: Action, input: Option<String>) -> Result<()> {
    edit(dir, |q| {
        use Action::*;
        use Status::*;
        match a {
            Paste => {
                let text = input.as_deref().ok_or_else(bad)?;
                let links = names::links(text);
                if links.is_empty() {
                    return Err(bad());
                }
                for link in links {
                    q.add(&link, "")?;
                }
                VIEW.lock().unwrap().offset = 0
            }
            // handled by the window host
            Folder | Browser(_) | Connect(_) | Disconnect(_) | Check | ExtensionFolder | CopyPath
            | OldFolder | ChooseFolder | DefaultFolder | OpenFile(_) | ShowFile(_) | CopyLink(_)
            | OpenLink(_) | DeleteFile(_) => {}
            Detail(id) => {
                let mut v = VIEW.lock().unwrap();
                v.detail = id;
                v.copied = false;
            }
            Options(open) => {
                let tools = if open { video::installed(dir) } else { None };
                let mut v = VIEW.lock().unwrap();
                v.options = open;
                v.tools = tools;
                v.folder = default_destination().map(|d| d.display().to_string()).unwrap_or_default();
            }
            Filter(kind) => {
                let mut v = VIEW.lock().unwrap();
                v.filter = kind.min(names::CATEGORIES.len());
                v.offset = 0;
            }
            VideoQuality(at) => q.quality = video::QUALITIES.get(at).ok_or_else(bad)?.to_string(),
            Sort => q.flat = !q.flat,
            Reload(id) => {
                let j = q.jobs.iter_mut().find(|j| j.id == id).ok_or_else(bad)?;
                if !j.reload
                    || j.link.is_empty()
                    || running(id).is_some()
                    || matches!(j.status, Queued | Running | Held)
                {
                    return Err(bad());
                }
                let _ = fs::remove_dir_all(dir.join(format!("part-{id}")));
                j.url = j.link.clone();
                j.status = Queued;
                j.error.clear();
                j.detail.clear();
                j.file.clear();
                (j.size, j.finished, j.choice, j.selected) = (0, 0, 0, false);
                j.qualities.clear();
            }
            Remove(id) => {
                match running(id) {
                    // its part folder goes when it stops
                    Some(p) => p.stop.store(true, Relaxed),
                    None => {
                        let _ = fs::remove_dir_all(dir.join(format!("part-{id}")));
                    }
                }
                q.jobs.retain(|j| j.id != id);
                let mut v = VIEW.lock().unwrap();
                if v.detail == Some(id) {
                    v.detail = None;
                }
                if v.offset >= q.jobs.len() {
                    v.offset = v.offset.saturating_sub(6);
                }
            }
            Limit => {
                q.limit = match q.limit {
                    0 => 256,
                    256 => 1024,
                    1024 => 4096,
                    _ => 0,
                };
                LIMITER.set_rate(q.limit)
            }
            Page(next) => {
                let mut v = VIEW.lock().unwrap();
                let shown = q.jobs.iter().filter(|j| v.shows(j)).count();
                v.offset = if next && v.offset + 6 < shown {
                    v.offset + 6
                } else if !next {
                    v.offset.saturating_sub(6)
                } else {
                    v.offset
                }
            }
            Toggle(id) | Cancel(id) | Quality(id) => {
                let j = q.jobs.iter_mut().find(|j| j.id == id).ok_or_else(bad)?;
                if matches!(j.status, Done | Cancelled) {
                    return Ok(());
                }
                if let Quality(_) = a {
                    if j.status == Choose {
                        j.choice = (j.choice + 1) % j.qualities.len().max(1)
                    }
                } else if let Some(p) = running(id) {
                    p.stop.store(true, Relaxed);
                    j.status = if matches!(a, Cancel(_)) {
                        Cancelled
                    } else if j.status == Paused {
                        Queued
                    } else {
                        Paused
                    }
                } else if matches!(a, Cancel(_)) {
                    j.status = Cancelled;
                    let _ = fs::remove_dir_all(dir.join(format!("part-{id}")));
                } else if matches!(j.status, Queued | Running) {
                    j.status = Paused
                } else {
                    j.selected = j.status == Choose;
                    j.error.clear();
                    j.status = Queued
                }
                if j.status == Status::Cancelled {
                    discard_url(j)
                }
            }
        }
        VIEW.lock().unwrap().queue = q.clone();
        Ok(())
    })
}
pub fn start() {
    std::thread::spawn(|| {
        let Ok(dir) = root() else {
            VIEW.lock().unwrap().error = true;
            return;
        };
        if safe_dir(&dir)
            .and_then(|_| regular(&dir.join("worker.lock")))
            .is_err()
        {
            VIEW.lock().unwrap().error = true;
            return;
        }
        let Ok(worker) = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(dir.join("worker.lock"))
        else {
            VIEW.lock().unwrap().error = true;
            return;
        };
        if worker.lock().is_err() {
            VIEW.lock().unwrap().error = true;
            return;
        }
        loop {
            match schedule(&dir) {
                Ok(started) => {
                    for (j, p) in started {
                        let dir = dir.clone();
                        std::thread::spawn(move || transfer_one(&dir, j, &p));
                    }
                }
                Err(_) => {
                    VIEW.lock().unwrap().error = true;
                    DIRTY.store(true, Relaxed);
                }
            }
            std::thread::sleep(Duration::from_millis(500))
        }
    });
}
/// Marks as many queued jobs running as may run, and hands them out.
fn schedule(dir: &Path) -> Result<Vec<(Job, Arc<Progress>)>> {
    let mut started = vec![];
    let result = edit(dir, |q| {
        let mut active = ACTIVE.lock().unwrap();
        // left "running" by a WinApril that ended, or by a state that could not be saved
        for j in &mut q.jobs {
            if j.status == Status::Running && !active.iter().any(|a| a.0 == j.id) {
                let part = dir.join(format!("part-{}", j.id));
                let out = part.join("result.mkv");
                let found = if j.name.contains(['/', '\\', ':']) {
                    None
                } else if j.dir.is_empty() {
                    same_file::is_same_file(&out, dir.join("files").join(&j.name))
                        .unwrap_or(false)
                        .then(|| j.name.clone())
                } else {
                    transfer::published(&out, &transfer::folder(j), &j.name)
                };
                if let Some(name) = found {
                    j.name = name;
                    j.status = Status::Done;
                    if !j.dir.is_empty() {
                        j.file = transfer::folder(j).join(&j.name).to_string_lossy().into_owned();
                    }
                    discard_url(j);
                } else {
                    j.status = Status::Queued
                }
            }
        }
        let limit = q.limit;
        if active.is_empty() {
            LIMITER.set_rate(limit);
        }
        let waiting = q.jobs.iter().filter(|j| j.status == Status::Queued).count();
        let share = limit / (active.len() + waiting).clamp(1, PARALLEL) as u32;
        for j in q.jobs.iter_mut() {
            if active.len() >= PARALLEL {
                break;
            }
            // a job paused and resumed at once waits for its old transfer to end
            if j.status == Status::Queued && !active.iter().any(|a| a.0 == j.id) {
                j.status = Status::Running;
                let p = Arc::new(Progress::shared(LIMITER.clone(), share));
                active.push((j.id, p.clone()));
                started.push((j.clone(), p));
            }
        }
        drop(active);
        VIEW.lock().unwrap().queue = q.clone();
        Ok(())
    });
    if result.is_err() {
        ACTIVE.lock().unwrap().retain(|a| !started.iter().any(|s| s.0.id == a.0));
    }
    result.map(|()| started)
}
/// Runs one job to its end and saves how it ended.
fn transfer_one(dir: &Path, mut j: Job, p: &Progress) {
    let id = j.id;
    let result = transfer::run(dir, &mut j, p);
    let saved = edit(dir, |q| {
        let clean = match q.jobs.iter_mut().find(|x| x.id == id) {
            Some(row) => {
                if result.is_ok() || row.status == Status::Running {
                    j.status = result.err().unwrap_or(Status::Done);
                    if j.status == Status::Done {
                        FINISHED.lock().unwrap().push(j.name.clone());
                    }
                    *row = j
                }
                let clean = matches!(row.status, Status::Done | Status::Cancelled);
                if clean {
                    discard_url(row)
                }
                clean
            }
            // taken out of the list while it ran
            None => true,
        };
        VIEW.lock().unwrap().queue = q.clone();
        Ok(clean)
    });
    match saved {
        Ok(true) => {
            let _ = fs::remove_dir_all(dir.join(format!("part-{id}")));
        }
        Err(_) => VIEW.lock().unwrap().error = true,
        _ => {}
    }
    ACTIVE.lock().unwrap().retain(|a| a.0 != id);
    DIRTY.store(true, Relaxed);
}
static DIRTY: AtomicBool = AtomicBool::new(true);
pub fn tick() -> bool {
    static LAST: Mutex<Vec<(u64, u64, Instant)>> = Mutex::new(Vec::new());
    let active = ACTIVE.lock().unwrap().clone();
    let mut last = LAST.lock().unwrap();
    let mut v = VIEW.lock().unwrap();
    // A native message can arrive while a long transfer is running.
    if !active.is_empty()
        && let Ok(dir) = root()
        && let Ok(bytes) = fs::read(dir.join("queue.json"))
        && let Ok(queue) = serde_json::from_slice::<Queue>(&bytes)
    {
        v.queue = queue;
    }
    let live: Vec<Live> = active
        .iter()
        .map(|(id, p)| {
            let bytes = p.bytes.load(Relaxed);
            let speed = last.iter().find(|l| l.0 == *id).map_or(0, |(_, n, t)| {
                (bytes.saturating_sub(*n) as f64 / t.elapsed().as_secs_f64().max(0.001)) as u64
            });
            Live {
                id: *id,
                bytes,
                total: p.total.load(Relaxed),
                speed,
                stage: p.stage.load(Relaxed),
                name: p.name.lock().unwrap().clone(),
            }
        })
        .collect();
    *last = live.iter().map(|l| (l.id, l.bytes, Instant::now())).collect();
    v.bytes = live.iter().map(|l| l.bytes).sum();
    // a share of the whole is only known when every size is
    v.total = if live.iter().all(|l| l.total > 0) { live.iter().map(|l| l.total).sum() } else { 0 };
    v.speed = live.iter().map(|l| l.speed).sum();
    v.live = live;
    static OLD: Mutex<Option<(usize, usize, usize)>> = Mutex::new(None);
    let key = (
        v.queue.jobs.len(),
        v.queue
            .jobs
            .iter()
            .filter(|j| j.status == Status::Held)
            .count(),
        v.queue
            .jobs
            .iter()
            .filter(|j| j.status == Status::Running)
            .count(),
    );
    let changed = OLD.lock().unwrap().replace(key) != Some(key);
    let status = bar::status(&v);
    let running = !active.is_empty();
    drop(v);
    bar::publish(status);
    DIRTY.swap(false, Relaxed) || running || changed
}
#[cfg(test)]
mod tests;
#[cfg(test)]
mod v2_tests;
