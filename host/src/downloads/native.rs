//! One length-prefixed JSON message from the extension, one reply. The browser starts a new process
//! for each message. Replies never carry a link or a header.
use super::session::Session;
use super::*;
use std::io::Read;

const LIMIT: usize = 262_144;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    id: String,
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    /// Absent in messages from the 0.6.0 extension: `{id, url}`, media files only.
    v: Option<u32>,
    op: Option<String>,
    id: Option<String>,
    url: Option<String>,
    name: Option<String>,
    mime: Option<String>,
    size: Option<i64>,
    items: Option<Vec<Link>>,
    quality: Option<String>,
    qualities: Option<Vec<String>>,
    browser: Option<String>,
    extension: Option<String>,
    /// With `prepare`, after a fetch without them was refused, and with `video`.
    cookie: Option<String>,
    referrer: Option<String>,
    agent: Option<String>,
}

/// What differs between the real host process and a test.
pub struct Host<'a> {
    /// Where new downloads go; `None` keeps WinApril's private folder.
    pub destination: Option<PathBuf>,
    /// Starts WinApril quietly; the host then waits for its download worker.
    pub launch: &'a dyn Fn(),
    pub wait: Duration,
}

/// The running app's worker holds `worker.lock` for as long as it lives.
fn alive(dir: &Path) -> bool {
    let path = dir.join("worker.lock");
    if regular(&path).is_err() {
        return false;
    }
    File::options()
        .read(true)
        .write(true)
        .open(path)
        .is_ok_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
}

fn ensure_app(dir: &Path, host: &Host) -> bool {
    if alive(dir) {
        return true;
    }
    (host.launch)();
    let start = Instant::now();
    while start.elapsed() < host.wait {
        std::thread::sleep(Duration::from_millis(100));
        if alive(dir) {
            return true;
        }
    }
    false
}

fn hex(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn state(s: Status) -> &'static str {
    match s {
        Status::Held => "held",
        Status::Queued | Status::Choose => "queued",
        Status::Running => "running",
        Status::Paused => "paused",
        Status::Done => "done",
        Status::Cancelled => "cancelled",
        Status::Failed | Status::Unsupported | Status::Muxer => "failed",
    }
}

type Reply = serde_json::Map<String, serde_json::Value>;
type Outcome = std::result::Result<Reply, &'static str>;

fn fields(value: serde_json::Value) -> Reply {
    match value {
        serde_json::Value::Object(m) => m,
        _ => Reply::new(),
    }
}

/// Adds one link from the browser. `Ok(true)` = it was already there.
fn add(
    q: &mut Queue,
    link: &Link,
    host: &Host,
    name: Option<&str>,
    held: bool,
    session: Option<&str>,
    page: Option<&str>,
) -> std::result::Result<bool, &'static str> {
    if !hex(&link.id) {
        return Err("invalid");
    }
    let url = valid(&link.url).map_err(|_| "invalid")?;
    let hint = name.map_or_else(|| names::from_url(&url), str::to_owned);
    if names::dangerous(&names::sanitize(&hint)) || names::dangerous(&names::from_url(&url)) {
        return Err("dangerous");
    }
    let before = q.jobs.len();
    if q.pending() >= 1000 {
        return Err("full");
    }
    q.add_with(
        url.as_str(),
        &link.id,
        Add {
            destination: host.destination.as_deref(),
            name,
            browser: true,
            held,
            session,
            page,
            ..Add::default()
        },
    )
    .map_err(|_| "conflict")?;
    Ok(q.jobs.len() == before)
}

fn run(dir: &Path, host: &Host, r: Request) -> Outcome {
    use serde_json::json;
    let op = match (r.v, r.op.as_deref()) {
        (None, None) => "media",
        (Some(2), Some(op)) => op,
        _ => return Err("version"),
    };
    let io = |_| "disk";
    match op {
        "media" => {
            let (Some(id), Some(url)) = (r.id, r.url) else {
                return Err("invalid");
            };
            let u = valid(&url).map_err(|_| "invalid")?;
            if !matches!(extension(&u).as_str(), "mp4" | "webm" | "mpd" | "m3u8") {
                return Err("type");
            }
            let link = Link { id, url };
            edit(dir, |q| Ok(add(q, &link, host, None, false, None, None))).map_err(io)??;
            ensure_app(dir, host);
            Ok(Reply::new())
        }
        "ping" => {
            if let Some(b) = r.browser.as_deref().filter(|b| matches!(*b, "chrome" | "edge"))
                && let Some(version) = r.extension.as_deref().filter(|v| {
                    v.len() <= 20 && v.chars().all(|c| c.is_ascii_digit() || c == '.')
                })
            {
                let _ = seen::record(dir, b, version);
            }
            Ok(fields(json!({"app": alive(dir)})))
        }
        "add" => {
            let single = r.id.zip(r.url).map(|(id, url)| Link { id, url });
            let items: Vec<Link> = match (single, r.items) {
                (Some(one), None) => vec![one],
                (None, Some(many)) if (1..=100).contains(&many.len()) => many,
                _ => return Err("invalid"),
            };
            // A quality picked on the page, from the list that `probe` returned.
            let picked = match (r.quality, r.qualities) {
                (Some(q), Some(list)) if items.len() == 1 && list.len() <= 100 => {
                    let at = list.iter().position(|x| *x == q).ok_or("invalid")?;
                    Some((list, at))
                }
                (None, None) => None,
                _ => return Err("invalid"),
            };
            let (mut added, mut duplicate, mut rejected) = (0, 0, 0);
            let mut why = None;
            edit(dir, |q| {
                for link in &items {
                    match add(q, link, host, None, false, None, None) {
                        Ok(true) => duplicate += 1,
                        Ok(false) => {
                            added += 1;
                            if let Some((list, at)) = &picked
                                && let Some(j) = q.jobs.last_mut()
                            {
                                (j.qualities, j.choice, j.selected) = (list.clone(), *at, true);
                            }
                        }
                        Err(e) => {
                            rejected += 1;
                            why = Some(e);
                        }
                    }
                }
                Ok(())
            })
            .map_err(io)?;
            if added + duplicate == 0 {
                return Err(why.unwrap_or("invalid"));
            }
            let app = ensure_app(dir, host);
            Ok(fields(
                json!({"added": added, "duplicate": duplicate, "rejected": rejected, "app": app}),
            ))
        }
        "prepare" => {
            let (Some(id), Some(url)) = (r.id, r.url) else {
                return Err("invalid");
            };
            let link = Link { id, url };
            if !hex(&link.id) {
                return Err("invalid");
            }
            let u = valid(&link.url).map_err(|_| "invalid")?;
            let name = r.name.unwrap_or_else(|| names::from_url(&u));
            if names::dangerous(&names::sanitize(&name)) || names::dangerous(&names::from_url(&u)) {
                return Err("dangerous");
            }
            if matches!(extension(&u).as_str(), "mpd" | "m3u8") {
                return Err("type");
            }
            let known = edit(dir, |q| {
                Ok((
                    q.find(&link.id).map(|j| j.status),
                    q.jobs.iter().any(|j| {
                        j.url == u.as_str()
                            && j.request != link.id
                            && matches!(j.status, Status::Held | Status::Queued | Status::Running)
                    }),
                ))
            })
            .map_err(io)?;
            match known {
                (Some(s), _) => return Ok(fields(json!({"state": state(s)}))),
                (None, true) => return Err("duplicate"),
                _ => {}
            }
            let page = r.referrer.clone();
            let session = Session::new(r.cookie, r.referrer, r.agent)?;
            transfer::probe(&u, r.mime.as_deref(), r.size.filter(|n| *n > 0), session.as_ref())?;
            // Only take a download over when something is there to finish it.
            if !ensure_app(dir, host) {
                return Err("app");
            }
            let sealed = match &session {
                Some(s) => Some(s.seal().ok_or("disk")?),
                None => None,
            };
            edit(dir, |q| {
                Ok(add(q, &link, host, Some(&name), true, sealed.as_deref(), page.as_deref()))
            })
            .map_err(io)??;
            Ok(fields(json!({"state": "held"})))
        }
        // A video page, for yt-dlp.
        "video" => {
            let id = r.id.filter(|id| hex(id)).ok_or("invalid")?;
            let u = r.url.as_deref().and_then(|u| valid(u).ok()).ok_or("invalid")?;
            let quality = match r.quality.as_deref().unwrap_or_default() {
                "" => None,
                q => Some(*video::QUALITIES.iter().find(|x| **x == q).ok_or("invalid")?),
            };
            // A Google account's cookies are never taken, whatever the extension sends.
            let cookie = r.cookie.filter(|_| !video::private_site(&u));
            let session = Session::new(cookie, r.referrer, r.agent)?;
            let sealed = match &session {
                Some(s) => Some(s.seal().ok_or("disk")?),
                None => None,
            };
            let duplicate = edit(dir, |q| {
                if q.pending() >= 1000 {
                    return Ok(Err("full"));
                }
                let before = q.jobs.len();
                let quality = quality.unwrap_or_else(|| q.quality());
                q.add_with(
                    u.as_str(),
                    &id,
                    Add {
                        destination: host.destination.as_deref(),
                        name: r.name.as_deref(),
                        browser: true,
                        session: sealed.as_deref(),
                        video: quality,
                        ..Add::default()
                    },
                )?;
                Ok(Ok(q.jobs.len() == before))
            })
            .map_err(io)??;
            let app = ensure_app(dir, host);
            Ok(fields(json!({
                "added": u32::from(!duplicate), "duplicate": u32::from(duplicate), "app": app
            })))
        }
        "commit" | "abort" | "status" => {
            let id = r.id.filter(|id| hex(id)).ok_or("invalid")?;
            let found = edit(dir, |q| {
                let Some(at) = q.jobs.iter().position(|j| j.request == id) else {
                    return Ok(None);
                };
                let mut now = q.jobs[at].status;
                if op == "commit" && now == Status::Held {
                    q.jobs[at].status = Status::Queued;
                    now = Status::Queued;
                }
                if op == "abort" && now == Status::Held {
                    q.jobs.remove(at);
                    return Ok(None);
                }
                Ok(Some(now))
            })
            .map_err(io)?;
            match (op, found) {
                ("abort", None) => Ok(fields(json!({"state": "missing"}))),
                ("abort", Some(_)) => Err("started"),
                ("commit", None) => Err("missing"),
                ("commit", Some(Status::Cancelled)) => Err("cancelled"),
                (_, found) => {
                    if op == "commit" {
                        ensure_app(dir, host);
                    }
                    Ok(fields(json!({"state": found.map_or("missing", state)})))
                }
            }
        }
        "probe" => {
            let u = r.url.as_deref().and_then(|u| valid(u).ok()).ok_or("invalid")?;
            if !matches!(extension(&u).as_str(), "mpd" | "m3u8") {
                return Err("type");
            }
            let qualities = media::variants(&u)?;
            Ok(fields(json!({"qualities": qualities})))
        }
        _ => Err("version"),
    }
}

pub fn serve_with(
    origin: &str,
    dir: &Path,
    mut input: impl Read,
    mut output: impl Write,
    host: &Host,
) -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../browser/native.json"))?;
    if manifest["allowed_origins"][0].as_str() != Some(origin) {
        return Err(bad());
    }
    let mut n = [0; 4];
    input.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n) as usize;
    if !(1..=LIMIT).contains(&n) {
        return Err(bad());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    let request: Request = serde_json::from_slice(&data)?;
    let id = request.id.clone().filter(|id| hex(id)).unwrap_or_default();
    let mut reply = match run(dir, host, request) {
        Ok(mut m) => {
            m.insert("ok".into(), true.into());
            m
        }
        Err(e) => fields(serde_json::json!({"ok": false, "error": e})),
    };
    reply.insert("id".into(), id.into());
    reply.insert("v".into(), 2.into());
    reply.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    let reply = serde_json::to_vec(&reply)?;
    output.write_all(&(reply.len() as u32).to_le_bytes())?;
    output.write_all(&reply)?;
    output.flush()
}

/// No destination and nothing to start: the 0.6.0 behaviour.
pub fn serve(origin: &str, dir: &Path, input: impl Read, output: impl Write) -> Result<()> {
    serve_with(
        origin,
        dir,
        input,
        output,
        &Host {
            destination: None,
            launch: &|| {},
            wait: Duration::ZERO,
        },
    )
}
