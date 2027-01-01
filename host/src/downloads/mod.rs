//! A single desktop worker owns transfers. Native messaging can only enqueue.
pub mod bar;
mod media;
pub mod native;
mod odm;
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
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Queue {
    pub jobs: Vec<Job>,
    pub limit: u32,
}
impl Queue {
    fn add(&mut self, s: &str, request: &str) -> Result<u64> {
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
                && matches!(j.status, Status::Queued | Status::Running)
                && request.is_empty()
        }) {
            return Ok(j.id);
        }
        let id = self
            .jobs
            .last()
            .map_or(0, |j| j.id)
            .checked_add(1)
            .ok_or_else(bad)?;
        let name = format!("{id}-{}", safe_name(&u));
        self.jobs.push(Job {
            id,
            request: request.into(),
            url: u.into(),
            name,
            status: Status::Queued,
            qualities: vec![],
            choice: 0,
            selected: false,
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
}
static VIEW: LazyLock<Mutex<View>> = LazyLock::new(Default::default);
pub fn view() -> View {
    VIEW.lock().unwrap().clone()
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
                q.add(input.as_deref().ok_or_else(bad)?.trim(), "")?;
                VIEW.lock().unwrap().offset = 0
            }
            Folder => {}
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
                            if !j.name.contains(['/', '\\', ':'])
                                && same_file::is_same_file(
                                    part.join("result.mkv"),
                                    dir.join("files").join(&j.name),
                                )
                                .unwrap_or(false)
                            {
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
    static OLD: Mutex<Option<(usize, usize)>> = Mutex::new(None);
    let key = (
        v.queue.jobs.len(),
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
