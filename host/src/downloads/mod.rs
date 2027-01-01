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
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use url::Url;
fn fingerprint(url: &str) -> String {
    format!("{:x}", Sha256::digest(url.as_bytes()))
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
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub limit: u32,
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
        // Avoid a second transfer after a lost native reply followed by manual paste.
        if let Some(j) = self.jobs.iter().find(|j| {
            j.url == u.as_str()
                && matches!(j.status, Status::Queued | Status::Running | Status::Held)
                && (request.is_empty() || options.browser)
        }) {
            return Ok(j.id);
        }
        let id = self
            .jobs
            .last()
            .map_or(0, |j| j.id)
            .checked_add(1)
            .ok_or_else(bad)?;
        let dir = options
            .destination
            .and_then(Path::to_str)
            .unwrap_or_default()
            .to_owned();
        let name = if dir.is_empty() {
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
}
struct Progress {
    stop: AtomicBool,
    bytes: AtomicU64,
    total: AtomicU64,
    limit: odm::SpeedLimiter,
}
impl Progress {
    fn new(limit: u32) -> Self {
        Self {
            stop: false.into(),
            bytes: 0.into(),
            total: 0.into(),
            limit: odm::SpeedLimiter::new(limit),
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
static ACTIVE: Mutex<Option<(u64, Arc<Progress>)>> = Mutex::new(None);
/// For the actions the window does itself.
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
            | OldFolder => {}
            Limit => {
                q.limit = match q.limit {
                    0 => 256,
                    256 => 1024,
                    1024 => 4096,
                    _ => 0,
                };
                if let Some((_, p)) = &*ACTIVE.lock().unwrap() {
                    p.limit.set_rate(q.limit)
                }
            }
            Page(next) => {
                let mut v = VIEW.lock().unwrap();
                v.offset = if next && v.offset + 6 < q.jobs.len() {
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
                } else if let Some((active, p)) = &*ACTIVE.lock().unwrap()
                    && *active == id
                {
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
        let mut first = true;
        loop {
            let next = edit(&dir, |q| {
                if first {
                    for j in &mut q.jobs {
                        if j.status == Status::Running {
                            let part = dir.join(format!("part-{}", j.id));
                            let out = part.join("result.mkv");
                            let found = if j.name.contains(['/', '\\', ':']) {
                                None
                            } else if j.dir.is_empty() {
                                same_file::is_same_file(&out, dir.join("files").join(&j.name))
                                    .unwrap_or(false)
                                    .then(|| j.name.clone())
                            } else {
                                transfer::published(&out, Path::new(&j.dir), &j.name)
                            };
                            if let Some(name) = found {
                                j.name = name;
                                j.status = Status::Done;
                                discard_url(j);
                            } else {
                                j.status = Status::Queued
                            }
                        }
                    }
                }
                let next = q
                    .jobs
                    .iter_mut()
                    .find(|j| j.status == Status::Queued)
                    .map(|j| {
                        j.status = Status::Running;
                        let p = Arc::new(Progress::new(q.limit));
                        *ACTIVE.lock().unwrap() = Some((j.id, p.clone()));
                        (j.clone(), p)
                    });
                VIEW.lock().unwrap().queue = q.clone();
                Ok(next)
            });
            if next.is_ok() {
                first = false
            } else {
                *ACTIVE.lock().unwrap() = None;
                VIEW.lock().unwrap().error = true;
                DIRTY.store(true, Relaxed);
            }
            if let Ok(Some((mut j, p))) = next {
                let result = transfer::run(&dir, &mut j, &p);
                let saved = edit(&dir, |q| {
                    let row = q.jobs.iter_mut().find(|x| x.id == j.id).ok_or_else(bad)?;
                    if result.is_ok() || row.status == Status::Running {
                        j.status = result.err().unwrap_or(Status::Done);
                        *row = j
                    }
                    let clean =
                        matches!(row.status, Status::Done | Status::Cancelled).then_some(row.id);
                    if clean.is_some() {
                        discard_url(row)
                    }
                    VIEW.lock().unwrap().queue = q.clone();
                    Ok(clean)
                });
                *ACTIVE.lock().unwrap() = None;
                match saved {
                    Ok(Some(id)) => {
                        let _ = fs::remove_dir_all(dir.join(format!("part-{id}")));
                    }
                    Err(_) => {
                        first = true;
                        VIEW.lock().unwrap().error = true;
                    }
                    _ => {}
                }
                DIRTY.store(true, Relaxed);
            } else {
                std::thread::sleep(Duration::from_millis(750))
            }
        }
    });
}
static DIRTY: AtomicBool = AtomicBool::new(true);
pub fn tick() -> bool {
    static LAST: Mutex<Option<(u64, u64, Instant)>> = Mutex::new(None);
    let active = ACTIVE.lock().unwrap();
    let mut last = LAST.lock().unwrap();
    let mut v = VIEW.lock().unwrap();
    // A native message can arrive while a long transfer is running.
    if active.is_some()
        && let Ok(dir) = root()
        && let Ok(bytes) = fs::read(dir.join("queue.json"))
        && let Ok(queue) = serde_json::from_slice::<Queue>(&bytes)
    {
        v.queue = queue;
    }
    v.bytes = 0;
    v.speed = 0;
    v.total = 0;
    if let Some((id, p)) = &*active {
        v.bytes = p.bytes.load(Relaxed);
        v.total = p.total.load(Relaxed);
        if let Some((prev, n, t)) = *last
            && prev == *id
        {
            v.speed = (v.bytes.saturating_sub(n) as f64 / t.elapsed().as_secs_f64()) as u64
        }
        *last = Some((*id, v.bytes, Instant::now()));
    } else {
        *last = None
    }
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
    let running = active.is_some();
    drop(v);
    bar::publish(status);
    DIRTY.swap(false, Relaxed) || running || changed
}
#[cfg(test)]
mod tests;
#[cfg(test)]
mod v2_tests;
