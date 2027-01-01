use super::*;
use std::io::Read;
use ureq::{Agent, Body, http::Response};
pub(super) fn client() -> Agent {
    Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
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
pub(super) fn get(a: &Agent, u: &Url) -> Result<Response<Body>> {
    let r = a
        .get(u.as_str())
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|_| bad())?;
    if r.status() != 200 || header(&r, "content-encoding").is_some_and(|s| s != "identity") {
        return Err(bad());
    }
    Ok(r)
}
pub(super) fn copy(
    mut r: Response<Body>,
    f: &mut impl Write,
    p: &Progress,
    expected: Option<u64>,
) -> Result<()> {
    let mut buf = [0; 16384];
    let mut n = 0;
    let mut reader = r.body_mut().as_reader();
    loop {
        p.check()?;
        let count = reader.read(&mut buf)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if expected.is_some_and(|e| n > e) {
            return Err(bad());
        }
        p.limit.consume(count);
        p.check()?;
        f.write_all(&buf[..count])?;
        p.bytes.fetch_add(count as u64, Relaxed);
    }
    if expected.is_some_and(|e| n != e) {
        return Err(bad());
    }
    Ok(())
}
fn ranges(a: &Agent, u: &Url, path: &Path, p: &Progress, total: u64, tag: &str) -> Result<()> {
    let meta = path.join("validator");
    let key = serde_json::to_vec(&(fingerprint(u.as_str()), tag, total))?;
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
                let r = a
                    .get(u.as_str())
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
                if let Err(e) = copy(r, &mut f, p, Some(end - start + 1)) {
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
fn direct(a: &Agent, u: &Url, path: &Path, out: &Path, p: &Progress) -> Result<()> {
    p.check()?;
    let probe = a
        .head(u.as_str())
        .header("Accept-Encoding", "identity")
        .call()
        .ok()
        .filter(|r| r.status() == 200);
    let tag = probe
        .as_ref()
        .and_then(|r| header(r, "etag"))
        .filter(|t| t.len() > 1 && t.starts_with('"') && t.ends_with('"'));
    let length = probe
        .as_ref()
        .and_then(|r| header(r, "content-length"))
        .and_then(|s| s.parse::<u64>().ok());
    let mut f = File::create(out)?;
    if let (Some(total), Some(tag)) = (length, tag)
        && (4..=i64::MAX as u64).contains(&total)
        && probe.as_ref().and_then(|r| header(r, "accept-ranges")) == Some("bytes")
    {
        p.total.store(total, Relaxed);
        ranges(a, u, path, p, total, tag)?;
        let mut buf = vec![0; 256 * 1024];
        for i in 0..4 {
            let mut part = File::open(path.join(i.to_string()))?;
            loop {
                p.check()?;
                let n = part.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                f.write_all(&buf[..n])?
            }
        }
        if f.metadata()?.len() != total {
            return Err(bad());
        }
    } else {
        let r = get(a, u)?;
        let expected = header(&r, "content-length").and_then(|s| s.parse().ok());
        p.total.store(expected.unwrap_or(0), Relaxed);
        copy(r, &mut f, p, expected)?;
    }
    f.sync_all()
}
pub(super) fn run(dir: &Path, j: &mut Job, p: &Progress) -> std::result::Result<(), Status> {
    let path = dir.join(format!("part-{}", j.id));
    let out = path.join("result.mkv");
    let u = valid(&j.url).map_err(|_| Status::Failed)?;
    // Never trust a filename restored from disk. Reconstruct the permitted stem.
    let generated = safe_name(&u);
    let suffix = j
        .name
        .strip_prefix(&format!("{}-", j.id))
        .ok_or(Status::Failed)?;
    if suffix != generated
        && !(matches!(extension(&u).as_str(), "mpd" | "m3u8")
            && suffix.split_once('.').is_some_and(|(stem, ext)| {
                Some(stem) == generated.split('.').next() && matches!(ext, "ts" | "mp4" | "webm")
            }))
    {
        return Err(Status::Failed);
    }
    safe_dir(&path)
        .and_then(|_| safe_dir(&dir.join("files")))
        .map_err(|_| Status::Failed)?;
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

    if dir.join("files").join(&j.name).exists() {
        return Err(Status::Failed);
    }
    if out.exists() {
        fs::remove_file(&out).map_err(|_| Status::Failed)?
    }
    let a = client();
    match extension(&u).as_str() {
        "mpd" | "m3u8" => media::download(&a, &u, &path, &out, j, p)?,
        _ => direct(&a, &u, &path, &out, p).map_err(|_| Status::Failed)?,
    }
    let dest = dir.join("files").join(&j.name);
    p.check()
        .and_then(|_| fs::hard_link(out, dest))
        .map_err(|_| Status::Failed)
}
