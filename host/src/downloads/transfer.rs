use super::session::{Session, dress};
use super::*;
use std::io::{self, Read};
use ureq::{Agent, Body, http::Response};
pub(super) fn client() -> Agent {
    Agent::config_builder()
        .proxy(None)
        // Redirects are followed here, one checked hop at a time; statuses are read, not thrown.
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .build()
        .into()
}
fn header<'a>(r: &'a Response<Body>, k: &str) -> Option<&'a str> {
    r.headers().get(k)?.to_str().ok()
}
/// A loopback, private or link-local literal.
fn local(u: &Url) -> bool {
    match u.host() {
        Some(url::Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
        Some(url::Host::Ipv4(a)) => {
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified()
        }
        Some(url::Host::Ipv6(a)) => {
            a.is_loopback()
                || a.is_unspecified()
                || (a.segments()[0] & 0xfe00) == 0xfc00
                || (a.segments()[0] & 0xffc0) == 0xfe80
                || a.to_ipv4_mapped().is_some()
        }
        None => true,
    }
}
/// The next hop, refusing HTTPS to HTTP and a public site pointing into the local network.
fn hop(from: &Url, location: &str) -> Option<Url> {
    let next = valid(from.join(location).ok()?.as_str()).ok()?;
    let downgrade = from.scheme() == "https" && next.scheme() != "https";
    let inward = !local(from) && local(&next);
    (!downgrade && !inward).then_some(next)
}
type Answer = (Url, Response<Body>);
/// Sends the request through at most five redirects. `Err` is a code shown to the user.
fn follow(
    u: &Url,
    send: impl Fn(&Url) -> std::result::Result<Response<Body>, ureq::Error>,
) -> std::result::Result<Answer, &'static str> {
    let mut u = u.clone();
    for _ in 0..=5 {
        let r = send(&u).map_err(|_| "network")?;
        if !matches!(r.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok((u, r));
        }
        u = header(&r, "location")
            .and_then(|l| hop(&u, l))
            .ok_or("redirect")?;
    }
    Err("redirect")
}
fn refusal(status: u16) -> &'static str {
    match status {
        401 | 403 | 407 => "auth",
        404 | 410 => "gone",
        _ => "server",
    }
}
/// Whether the server gzipped the body on its own, though identity was asked for: some storage
/// always does. Any other encoding cannot be read, so the browser keeps the file.
pub(super) fn gzipped(r: &Response<Body>) -> std::result::Result<bool, &'static str> {
    match header(r, "content-encoding").map(str::trim) {
        None => Ok(false),
        Some(e) if e.eq_ignore_ascii_case("identity") => Ok(false),
        Some(e) if e.eq_ignore_ascii_case("gzip") || e.eq_ignore_ascii_case("x-gzip") => Ok(true),
        _ => Err("unsupported"),
    }
}
/// A file that is a gzip archive itself is saved as it comes, as browsers do.
fn archive(name: &str, r: &Response<Body>) -> bool {
    matches!(names::file_extension(name).as_str(), "gz" | "tgz" | "svgz")
        || header(r, "content-type").is_some_and(|t| {
            ["application/gzip", "application/x-gzip", "application/x-gunzip"]
                .iter()
                .any(|g| t.trim_start().starts_with(g))
        })
}
/// The body, unpacked when the server gzipped it.
pub(super) fn plain<'a>(r: &'a mut Response<Body>) -> Box<dyn Read + 'a> {
    let packed = gzipped(r) == Ok(true);
    let raw = r.body_mut().as_reader();
    if packed {
        Box::new(flate2::read::MultiGzDecoder::new(raw))
    } else {
        Box::new(raw)
    }
}
pub(super) fn get(a: &Agent, u: &Url) -> std::result::Result<Answer, &'static str> {
    get_as(a, u, None)
}
fn get_as(a: &Agent, asked: &Url, s: Option<&Session>) -> std::result::Result<Answer, &'static str> {
    let (u, r) = follow(asked, |u| {
        dress(a.get(u.as_str()), s, asked, u)
            .header("Accept-Encoding", "identity")
            .call()
    })?;
    if r.status() != 200 {
        return Err(refusal(r.status().as_u16()));
    }
    gzipped(&r)?;
    Ok((u, r))
}
fn head(a: &Agent, asked: &Url, s: Option<&Session>) -> std::result::Result<Answer, &'static str> {
    follow(asked, |u| {
        dress(a.head(u.as_str()), s, asked, u)
            .header("Accept-Encoding", "identity")
            .call()
    })
}
fn html(r: &Response<Body>) -> bool {
    header(r, "content-type").is_some_and(|t| t.trim_start().starts_with("text/html"))
}
/// May WinApril fetch this on its own, with what `s` carries, and get the same file?
/// Nothing of the body is kept.
pub(super) fn probe(
    u: &Url,
    mime: Option<&str>,
    size: Option<i64>,
    s: Option<&Session>,
) -> std::result::Result<(), &'static str> {
    let a = client();
    let r = match head(&a, u, s) {
        Ok((_, r)) if r.status() == 200 => r,
        // some servers refuse HEAD only
        _ => get_as(&a, u, s)?.1,
    };
    gzipped(&r)?;
    if html(&r) && !mime.is_some_and(|m| m.starts_with("text/html")) {
        return Err("html");
    }
    if header(&r, "content-disposition")
        .and_then(names::disposition)
        .is_some_and(|n| names::dangerous(&names::sanitize(&n)))
    {
        return Err("dangerous");
    }
    let length = header(&r, "content-length").and_then(|s| s.parse::<i64>().ok());
    if size.is_some_and(|s| length != Some(s)) {
        return Err("size");
    }
    Ok(())
}
/// What arrives from the network: counted, held to the speed limit and stoppable.
struct Wire<'a, R> {
    from: R,
    p: &'a Progress,
    count: u64,
    expected: Option<u64>,
}
impl<R: Read> Read for Wire<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.p.check()?;
        let n = self.from.read(buf)?;
        self.count += n as u64;
        if self.expected.is_some_and(|e| self.count > e) {
            return Err(bad());
        }
        self.p.limit.consume(n);
        self.p.check()?;
        self.p.bytes.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}
/// Writes the body to `f`. `expected` and the progress count what arrives, before unpacking.
pub(super) fn copy(
    mut r: Response<Body>,
    f: &mut impl Write,
    p: &Progress,
    expected: Option<u64>,
    unpack: bool,
) -> Result<()> {
    let mut wire = Wire {
        from: r.body_mut().as_reader(),
        p,
        count: 0,
        expected,
    };
    let mut gzip;
    let from: &mut dyn Read = if unpack {
        gzip = flate2::read::MultiGzDecoder::new(&mut wire);
        &mut gzip
    } else {
        &mut wire
    };
    let mut buf = [0; 16384];
    loop {
        let count = from.read(&mut buf)?;
        if count == 0 {
            break;
        }
        f.write_all(&buf[..count])?;
    }
    if expected.is_some_and(|e| wire.count != e) {
        return Err(bad());
    }
    Ok(())
}
fn ranges(
    a: &Agent,
    asked: &Url,
    u: &Url,
    path: &Path,
    p: &Progress,
    total: u64,
    tag: &str,
    s: Option<&Session>,
) -> Result<()> {
    let meta = path.join("validator");
    let key = serde_json::to_vec(&(fingerprint(asked.as_str()), tag, total))?;
    if fs::read(&meta).ok().as_ref() != Some(&key) {
        for i in 0..4 {
            let file = path.join(i.to_string());
            if file.exists() {
                fs::remove_file(file)?
            }
        }
        atomic(&meta, &key)?;
    }
    let boundary = |i: u64| (total / 4) * i + (total % 4).min(i);
    std::thread::scope(|scope| {
        let mut threads = vec![];
        for i in 0..4 {
            let file = path.join(i.to_string());
            let lo = boundary(i);
            let end = boundary(i + 1) - 1;
            threads.push(scope.spawn(move || -> Result<()> {
                let mut f = File::options().create(true).append(true).open(file)?;
                let done = f.metadata()?.len();
                if done > end - lo + 1 {
                    return Err(bad());
                }
                p.bytes.fetch_add(done, Relaxed);
                let start = lo + done;
                if start > end {
                    return Ok(());
                }
                p.check()?;
                // `u` is where the redirects ended: the sign-in stays with the origin asked for
                let r = dress(a.get(u.as_str()), s, asked, u)
                    .header("Accept-Encoding", "identity")
                    .header("If-Match", tag)
                    .header("Range", format!("bytes={start}-{end}"))
                    .call()
                    .map_err(|_| bad())?;
                if r.status() != 206
                    || header(&r, "etag") != Some(tag)
                    || header(&r, "content-encoding").is_some_and(|s| s != "identity")
                    || header(&r, "content-range").and_then(odm::parse_content_range)
                        != Some((start, end, Some(total)))
                {
                    return Err(bad());
                }
                if let Err(e) = copy(r, &mut f, p, Some(end - start + 1), false) {
                    // Never promote a full piece after a framing error.
                    if f.metadata()?.len() > end - lo {
                        f.set_len(done)?
                    }
                    return Err(e);
                }
                f.sync_all()
            }));
        }
        for t in threads {
            t.join().map_err(|_| bad())??
        }
        Ok(())
    })
}
/// Takes the server's file name for a link that had no better one, and refuses what must not be saved.
fn accept(j: &mut Job, r: &Response<Body>) -> std::result::Result<(), &'static str> {
    if j.dir.is_empty() {
        return Ok(());
    }
    if !j.named
        && let Some(name) = header(r, "content-disposition").and_then(names::disposition)
    {
        let name = names::sanitize(&name);
        if names::dangerous(&name) {
            if j.browser {
                return Err("dangerous");
            }
            j.name = format!("{name}.bin");
        } else {
            j.name = name;
        }
    }
    // a sign-in or error page served in place of the file
    if html(r) && !matches!(names::file_extension(&j.name).as_str(), "html" | "htm" | "" | "php") {
        return Err("html");
    }
    Ok(())
}
/// A link typed or pasted into WinApril that answers with a web page: nobody wants the page itself,
/// so yt-dlp looks for its video.
fn web_page(j: &Job, u: &Url, r: &Response<Body>) -> bool {
    !j.browser
        && !j.dir.is_empty()
        && html(r)
        && header(r, "content-disposition").is_none()
        && !matches!(names::file_extension(u.path()).as_str(), "html" | "htm")
}
fn direct(
    a: &Agent,
    u: &Url,
    path: &Path,
    out: &Path,
    j: &mut Job,
    p: &Progress,
) -> std::result::Result<(), &'static str> {
    p.check().map_err(|_| "stopped")?;
    let session = Session::open(&j.session);
    let s = session.as_ref();
    let probe = head(a, u, s).ok().filter(|(_, r)| r.status() == 200);
    let tag = probe
        .as_ref()
        .and_then(|(_, r)| header(r, "etag"))
        .filter(|t| t.len() > 1 && t.starts_with('"') && t.ends_with('"'));
    let length = probe
        .as_ref()
        .and_then(|(_, r)| header(r, "content-length"))
        .and_then(|s| s.parse::<u64>().ok());
    let mut f = File::create(out).map_err(|_| "disk")?;
    if let (Some(total), Some(tag), Some((last, answer))) = (length, tag, probe.as_ref())
        && (4..=i64::MAX as u64).contains(&total)
        && header(answer, "accept-ranges") == Some("bytes")
        && gzipped(answer) == Ok(false)
    {
        if web_page(j, u, answer) {
            return Err("page");
        }
        accept(j, answer)?;
        p.total.store(total, Relaxed);
        // the piece key stays with the link that was asked for: signed targets change every time
        ranges(a, u, last, path, p, total, tag, s).map_err(|_| "network")?;
        let mut buf = vec![0; 256 * 1024];
        for i in 0..4 {
            let mut part = File::open(path.join(i.to_string())).map_err(|_| "disk")?;
            loop {
                p.check().map_err(|_| "stopped")?;
                let n = part.read(&mut buf).map_err(|_| "disk")?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n]).map_err(|_| "disk")?
            }
        }
        if f.metadata().map_err(|_| "disk")?.len() != total {
            return Err("network");
        }
    } else {
        let (_, r) = get_as(a, u, s)?;
        if web_page(j, u, &r) {
            return Err("page");
        }
        accept(j, &r)?;
        let expected = header(&r, "content-length").and_then(|s| s.parse().ok());
        p.total.store(expected.unwrap_or(0), Relaxed);
        let unpack = gzipped(&r)? && !archive(&j.name, &r);
        copy(r, &mut f, p, expected, unpack).map_err(|_| "network")?;
    }
    f.sync_all().map_err(|_| "disk")
}

/// Windows' "this file came from the Internet" mark. No link is written into it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) const ZONE: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";
fn mark(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        // fails only where the disk has no streams (FAT, some network shares)
        let _ = fs::write(stream, ZONE);
    }
    #[cfg(not(windows))]
    let _ = path;
}
fn identical(a: &Path, b: &Path) -> bool {
    if same_file::is_same_file(a, b).unwrap_or(false) {
        return true;
    }
    let (Ok(mut a), Ok(mut b)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let len = |f: &File| f.metadata().map(|m| m.len()).ok();
    if len(&a) != len(&b) || len(&a) == Some(0) {
        return false;
    }
    let (mut x, mut y) = (vec![0; 65536], vec![0; 65536]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return true;
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}
/// The name under which this finished file is already in `dir`, if it is.
pub(super) fn published(out: &Path, dir: &Path, name: &str) -> Option<String> {
    (0..100)
        .map(|n| names::numbered(name, n))
        .find(|n| identical(out, &dir.join(n)))
}
/// Puts the finished file into `dir` without ever replacing anything there. Running it again after a
/// crash finds the same file and adds nothing.
fn publish(out: &Path, dir: &Path, name: &str) -> Result<String> {
    mark(out);
    for n in 0..1000 {
        let candidate = names::numbered(name, n);
        let dest = dir.join(&candidate);
        if dest.symlink_metadata().is_ok() {
            if regular(&dest).is_ok() && identical(out, &dest) {
                return Ok(candidate);
            }
            continue;
        }
        match fs::hard_link(out, &dest) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            // another disk: copy beside the target, then rename without replacing
            Err(_) => {
                let mut temp = tempfile::NamedTempFile::new_in(dir)?;
                io::copy(&mut File::open(out)?, &mut temp)?;
                temp.as_file().sync_all()?;
                mark(temp.path());
                match temp.persist_noclobber(&dest) {
                    Ok(_) => return Ok(candidate),
                    Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e.error),
                }
            }
        }
    }
    Err(bad())
}

fn fail(j: &mut Job, why: &str) -> Status {
    j.error = why.into();
    Status::Failed
}
/// Never trust a filename restored from disk.
fn checked_name(j: &Job, u: &Url) -> bool {
    if !j.dir.is_empty() {
        return Path::new(&j.dir).is_absolute()
            && names::sanitize(&j.name) == j.name
            && !names::dangerous(&j.name);
    }
    // 0.6.0 jobs: reconstruct the permitted stem
    let generated = safe_name(u);
    let Some(suffix) = j.name.strip_prefix(&format!("{}-", j.id)) else {
        return false;
    };
    suffix == generated
        || (matches!(extension(u).as_str(), "mpd" | "m3u8")
            && suffix.split_once('.').is_some_and(|(stem, ext)| {
                Some(stem) == generated.split('.').next() && matches!(ext, "ts" | "mp4" | "webm")
            }))
}
pub(super) fn run(dir: &Path, j: &mut Job, p: &Progress) -> std::result::Result<(), Status> {
    j.error.clear();
    j.detail.clear();
    let path = dir.join(format!("part-{}", j.id));
    let out = path.join("result.mkv");
    let u = valid(&j.url).map_err(|_| Status::Failed)?;
    if !checked_name(j, &u) {
        return Err(fail(j, "name"));
    }
    let target = if j.dir.is_empty() {
        dir.join("files")
    } else {
        PathBuf::from(&j.dir)
    };
    safe_dir(&path)
        .and_then(|_| safe_dir(&target))
        .map_err(|_| fail(j, "disk"))?;
    for name in [
        "result.mkv",
        "0",
        "1",
        "2",
        "3",
        "track0",
        "track1",
        "validator",
    ] {
        regular(&path.join(name)).map_err(|_| Status::Failed)?
    }

    if j.dir.is_empty() && target.join(&j.name).exists() {
        return Err(fail(j, "exists"));
    }
    if out.exists() {
        fs::remove_file(&out).map_err(|_| fail(j, "disk"))?
    }
    let a = client();
    if !j.video.is_empty() {
        video_into(dir, j, p, &out)?;
    } else {
        match extension(&u).as_str() {
            "mpd" | "m3u8" => media::download(&a, &u, &path, &out, j, p)?,
            _ => match direct(&a, &u, &path, &out, j, p) {
                Err("page") => {
                    j.video = if j.preset.is_empty() { "best".into() } else { j.preset.clone() };
                    let _ = fs::remove_file(&out);
                    video_into(dir, j, p, &out)?;
                }
                done => done.map_err(|e| fail(j, e))?,
            },
        }
    }
    p.check().map_err(|_| Status::Failed)?;
    let size = fs::metadata(&out).map(|m| m.len()).map_err(|_| fail(j, "disk"))?;
    if j.dir.is_empty() {
        mark(&out);
        fs::hard_link(out, target.join(&j.name)).map_err(|_| fail(j, "disk"))?;
        j.file = target.join(&j.name).to_string_lossy().into_owned();
    } else {
        let folder = folder(j);
        safe_dir(&folder).map_err(|_| fail(j, "disk"))?;
        j.name = publish(&out, &folder, &j.name).map_err(|_| fail(j, "disk"))?;
        j.file = folder.join(&j.name).to_string_lossy().into_owned();
    }
    (j.size, j.finished) = (size, now());
    Ok(())
}
/// The folder this job's file goes into: the chosen one, or the one for its kind inside it.
pub(super) fn folder(j: &Job) -> PathBuf {
    let dir = PathBuf::from(&j.dir);
    if j.sort { dir.join(names::CATEGORIES[names::category(&j.name)]) } else { dir }
}
/// yt-dlp's file for the job's page, moved to where every engine leaves its result.
fn video_into(dir: &Path, j: &mut Job, p: &Progress, out: &Path) -> std::result::Result<(), Status> {
    let made = video::run(dir, j, p).map_err(|(code, detail)| {
        j.detail = detail;
        fail(j, code)
    })?;
    let name = names::sanitize(made.file_name().and_then(|n| n.to_str()).unwrap_or_default());
    if names::dangerous(&name) {
        return Err(fail(j, "dangerous"));
    }
    j.name = name;
    fs::rename(made, out).map_err(|_| fail(j, "disk"))
}
