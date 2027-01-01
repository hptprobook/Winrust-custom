//! Videos from web pages, through yt-dlp. yt-dlp, Deno (YouTube needs a JavaScript runtime) and ffmpeg
//! are not shipped with WinApril: they are fetched from their official GitHub releases on first use and
//! checked against the SHA-256 GitHub publishes for each file.
use super::session::Session;
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    process::{Command, Stdio},
    sync::mpsc,
};

/// What `Progress::stage` says besides plain downloading.
pub const STAGE_TOOLS: u8 = 1;
pub const STAGE_JOIN: u8 = 2;

/// The picks offered everywhere, in order.
pub const QUALITIES: [&str; 4] = ["best", "1080", "720", "mp3"];

const DAY: u64 = 86_400;
const MEDIA: [&str; 12] = [
    "mp4", "webm", "mkv", "mov", "flv", "ts", "3gp", "m4a", "mp3", "ogg", "opus", "wav",
];
/// Sites whose pages are handed to yt-dlp without looking at them first.
const PLATFORMS: [&str; 16] = [
    "youtube.com", "youtu.be", "tiktok.com", "facebook.com", "fb.watch", "instagram.com",
    "x.com", "twitter.com", "vimeo.com", "dailymotion.com", "dai.ly", "twitch.tv",
    "reddit.com", "soundcloud.com", "bilibili.com", "b23.tv",
];

/// The part of a host name a site owns: `www.facebook.com` → `facebook.com`.
fn registrable(host: &str) -> String {
    let labels: Vec<&str> = host.trim_end_matches('.').split('.').collect();
    let n = labels.len();
    if n <= 2 || host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_ascii_lowercase();
    }
    // `example.com.vn`, `example.co.uk`
    let keep = if labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 { 3 } else { 2 };
    labels[n - keep..].join(".").to_ascii_lowercase()
}

/// A Google or YouTube address: WinApril never hands their cookies to yt-dlp.
pub fn private_site(u: &Url) -> bool {
    let site = registrable(u.host_str().unwrap_or_default());
    let name = site.split('.').next().unwrap_or_default();
    matches!(name, "google" | "youtube" | "youtube-nocookie" | "googlevideo" | "googleusercontent" | "googleapis")
        || site == "youtu.be"
}

/// A page of a known video site (not a file on it).
pub fn platform(u: &Url) -> bool {
    let host = u.host_str().unwrap_or_default();
    (PLATFORMS.contains(&registrable(host).as_str()) || host == "v.redd.it")
        && matches!(extension(u).rsplit('/').next().unwrap_or_default(), "" | "html" | "php")
}

/// The cookie file yt-dlp reads, every cookie scoped to the site of the page they came from.
fn netscape(u: &Url, header: &str) -> String {
    let domain = format!(".{}", registrable(u.host_str().unwrap_or_default()));
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for pair in header.split(';') {
        if let Some((name, value)) = pair.trim().split_once('=')
            && !name.is_empty()
        {
            out.push_str(&format!("{domain}\tTRUE\t/\tFALSE\t0\t{name}\t{value}\n"));
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Tool {
    repo: &'static str,
    /// The release file: a whole name, or an ending when it starts with `-`.
    asset: &'static str,
    /// What is kept from it.
    files: &'static [&'static str],
}
const YTDLP: Tool = Tool { repo: "yt-dlp/yt-dlp", asset: "yt-dlp.exe", files: &["yt-dlp.exe"] };
const DENO: Tool = Tool { repo: "denoland/deno", asset: "deno-x86_64-pc-windows-msvc.zip", files: &["deno.exe"] };
const FFMPEG: Tool = Tool { repo: "GyanD/codexffmpeg", asset: "-essentials_build.zip", files: &["ffmpeg.exe", "ffprobe.exe"] };

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}
#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Checked {
    tag: String,
    at: u64,
}

/// Where the tools live, inside the downloads folder of this Windows user.
fn tools_dir(downloads: &Path) -> PathBuf {
    downloads.join("tools")
}

fn checked(tools: &Path) -> Checked {
    fs::read(tools.join("yt-dlp.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

/// The yt-dlp release in use; `None` until all tools are there.
pub fn installed(downloads: &Path) -> Option<String> {
    let tools = tools_dir(downloads);
    [YTDLP, DENO, FFMPEG]
        .iter()
        .all(|t| t.files.iter().all(|f| tools.join(f).is_file()))
        .then(|| checked(&tools).tag)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}

type Code<T> = std::result::Result<T, &'static str>;

fn latest(tool: &Tool) -> Code<(String, Asset)> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", tool.repo);
    let mut r = agent()
        .get(&url)
        .header("User-Agent", "WinApril")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|_| "network")?;
    let text = r.body_mut().read_to_string().map_err(|_| "network")?;
    let release: Release = serde_json::from_str(&text).map_err(|_| "tools")?;
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == tool.asset || (tool.asset.starts_with('-') && a.name.ends_with(tool.asset)))
        .ok_or("tools")?;
    Ok((release.tag_name, asset))
}

/// Downloads one release file into `to` and refuses it unless its SHA-256 is GitHub's.
fn fetch(asset: &Asset, to: &mut impl Write, p: &Progress) -> Code<()> {
    let expected = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).ok_or("tools")?;
    if !asset.browser_download_url.starts_with("https://github.com/") {
        return Err("tools");
    }
    let mut r = agent()
        .get(&asset.browser_download_url)
        .header("User-Agent", "WinApril")
        .call()
        .map_err(|_| "network")?;
    let mut from = r.body_mut().as_reader();
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut count = 0u64;
    loop {
        p.check().map_err(|_| "stopped")?;
        let n = from.read(&mut buf).map_err(|_| "network")?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > asset.size {
            return Err("tools");
        }
        hash.update(&buf[..n]);
        to.write_all(&buf[..n]).map_err(|_| "disk")?;
        p.bytes.fetch_add(n as u64, Relaxed);
    }
    (count == asset.size && format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected))
        .then_some(())
        .ok_or("tools")
}

fn number(bytes: &[u8], at: usize, len: usize) -> Code<u64> {
    let part = bytes.get(at..at + len).ok_or("tools")?;
    Ok(part.iter().rev().fold(0, |n, &b| n << 8 | u64::from(b)))
}

/// Writes the entry named `wanted` (in any folder) to `out`. Only what the two release archives use:
/// stored or deflated entries, no ZIP64, no encryption.
fn unzip(file: &mut File, wanted: &str, out: &mut impl Write) -> Code<()> {
    let bad = |_| "tools";
    let length = file.seek(SeekFrom::End(0)).map_err(bad)?;
    let tail_at = length.saturating_sub(66_000);
    file.seek(SeekFrom::Start(tail_at)).map_err(bad)?;
    let mut tail = vec![];
    file.read_to_end(&mut tail).map_err(bad)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or("tools")?;
    let (size, offset) = (number(&tail, end + 12, 4)?, number(&tail, end + 16, 4)?);
    if offset.checked_add(size).is_none_or(|n| n > length) {
        return Err("tools");
    }
    file.seek(SeekFrom::Start(offset)).map_err(bad)?;
    let mut list = vec![0; size as usize];
    file.read_exact(&mut list).map_err(bad)?;
    let mut at = 0;
    while number(&list, at, 4) == Ok(0x0201_4b50) {
        let method = number(&list, at + 10, 2)?;
        let packed = number(&list, at + 20, 4)?;
        let plain = number(&list, at + 24, 4)?;
        let name_len = number(&list, at + 28, 2)? as usize;
        let skip = number(&list, at + 30, 2)? as usize + number(&list, at + 32, 2)? as usize;
        let local = number(&list, at + 42, 4)?;
        let name = list.get(at + 46..at + 46 + name_len).ok_or("tools")?;
        at += 46 + name_len + skip;
        if name.rsplit(|&b| b == b'/').next() != Some(wanted.as_bytes()) {
            continue;
        }
        let mut header = [0; 30];
        file.seek(SeekFrom::Start(local)).map_err(bad)?;
        file.read_exact(&mut header).map_err(bad)?;
        if number(&header, 0, 4)? != 0x0403_4b50 {
            return Err("tools");
        }
        let data = local + 30 + number(&header, 26, 2)? + number(&header, 28, 2)?;
        file.seek(SeekFrom::Start(data)).map_err(bad)?;
        let raw = file.take(packed);
        let written = match method {
            0 => io::copy(&mut { raw }, out),
            8 => io::copy(&mut flate2::read::DeflateDecoder::new(raw).take(plain + 1), out),
            _ => return Err("tools"),
        }
        .map_err(|_| "disk")?;
        return (written == plain).then_some(()).ok_or("tools");
    }
    Err("tools")
}

/// Puts a finished temporary file in place. Windows cannot overwrite a running program but can rename it.
fn place(temp: tempfile::NamedTempFile, to: &Path) -> Code<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file().set_permissions(fs::Permissions::from_mode(0o755)).map_err(|_| "disk")?;
    }
    if to.exists() {
        let mut old = to.as_os_str().to_owned();
        old.push(".old");
        let _ = fs::remove_file(&old);
        fs::rename(to, &old).map_err(|_| "disk")?;
    }
    temp.persist(to).map(drop).map_err(|_| "disk")
}

fn install(tools: &Path, tool: &Tool, asset: &Asset, p: &Progress) -> Code<()> {
    let mut temp = tempfile::NamedTempFile::new_in(tools).map_err(|_| "disk")?;
    fetch(asset, &mut temp, p)?;
    if !asset.name.ends_with(".zip") {
        return place(temp, &tools.join(tool.files[0]));
    }
    for name in tool.files {
        let mut out = tempfile::NamedTempFile::new_in(tools).map_err(|_| "disk")?;
        unzip(temp.as_file_mut(), name, &mut out)?;
        place(out, &tools.join(name))?;
    }
    Ok(())
}

/// Fetches whatever of `wanted` is missing, and once a day looks for a newer yt-dlp.
fn ensure(downloads: &Path, wanted: &[&Tool], p: &Progress) -> Code<()> {
    static ONE: Mutex<()> = Mutex::new(());
    // another video may be fetching them right now
    let _one = loop {
        match ONE.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(_) => {
                p.check().map_err(|_| "stopped")?;
                p.stage.store(STAGE_TOOLS, Relaxed);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    };
    let tools = tools_dir(downloads);
    safe_dir(&tools).map_err(|_| "disk")?;
    let missing: Vec<&&Tool> = wanted.iter().filter(|t| t.files.iter().any(|f| !tools.join(f).is_file())).collect();
    let mut known = checked(&tools);
    let updates = wanted.iter().any(|t| t.repo == YTDLP.repo) && now().saturating_sub(known.at) >= DAY;
    let mut plan = vec![];
    for tool in &missing {
        p.stage.store(STAGE_TOOLS, Relaxed);
        let (tag, asset) = latest(tool)?;
        if tool.repo == YTDLP.repo {
            known = Checked { tag, at: now() };
        }
        plan.push((**tool, asset));
    }
    // a failed look for an update never stops a download: the copy in place is used
    let mut update = None;
    if updates
        && !missing.iter().any(|t| t.repo == YTDLP.repo)
        && let Ok((tag, asset)) = latest(&YTDLP)
    {
        if tag == known.tag {
            known.at = now();
        } else {
            update = Some((tag, asset));
        }
    }
    if plan.is_empty() && update.is_none() {
        p.stage.store(0, Relaxed);
        return save(&tools, &known);
    }
    p.stage.store(STAGE_TOOLS, Relaxed);
    p.bytes.store(0, Relaxed);
    p.total.store(
        plan.iter().map(|(_, a)| a.size).sum::<u64>() + update.as_ref().map_or(0, |(_, a)| a.size),
        Relaxed,
    );
    for (tool, asset) in &plan {
        install(&tools, tool, asset, p)?;
    }
    if let Some((tag, asset)) = update
        && install(&tools, &YTDLP, &asset, p).is_ok()
    {
        known = Checked { tag, at: now() };
    }
    p.check().map_err(|_| "stopped")?;
    p.stage.store(0, Relaxed);
    p.bytes.store(0, Relaxed);
    p.total.store(0, Relaxed);
    save(&tools, &known)
}

fn save(tools: &Path, known: &Checked) -> Code<()> {
    let data = serde_json::to_vec(known).map_err(|_| "disk")?;
    atomic(&tools.join("yt-dlp.json"), &data).map_err(|_| "disk")
}

/// ffmpeg for a stream the old engine joins, when none sits beside WinApril.exe.
pub(super) fn muxer(downloads: &Path, p: &Progress) -> PathBuf {
    // Only Windows builds are shipped; elsewhere (the tests) nothing is fetched.
    if cfg!(windows) {
        let _ = ensure(downloads, &[&FFMPEG], p);
        p.stage.store(0, Relaxed);
    }
    tools_dir(downloads).join("ffmpeg.exe")
}

/// What yt-dlp wrote to its error stream, as one of the codes the page explains.
fn classify(text: &str) -> &'static str {
    let t = text.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["drm"]) {
        "protected"
    } else if has(&["not a bot", "confirm you’re not", "confirm you're not", "http error 429", "too many requests", "ip address is blocked"]) {
        "blocked"
    } else if has(&["login", "log in", "sign in", "signin", "--cookies", "registered users", "private video", "this video is private", "members-only"]) {
        "auth"
    } else if has(&["unsupported url", "is not a valid url"]) {
        "site"
    } else if has(&["http error 404", "http error 410", "video unavailable", "has been removed", "does not exist", "no longer available"]) {
        "gone"
    } else if has(&["no video formats", "no video could be found", "there is no video", "no media found"]) {
        "novideo"
    } else if has(&["live event", "is live", "premieres in"]) {
        "live"
    } else if has(&["timed out", "connection", "getaddrinfo", "name resolution", "unable to download", "ssl"]) {
        "network"
    } else {
        "video"
    }
}

/// The first error line for the detail page, without any address in it.
fn reason(text: &str) -> String {
    let line = text.lines().find(|l| l.starts_with("ERROR:")).unwrap_or_default();
    line.trim_start_matches("ERROR:")
        .split_whitespace()
        .map(|w| if w.contains("://") { "…" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect()
}

#[cfg(windows)]
struct Group(windows_sys::Win32::Foundation::HANDLE);
/// yt-dlp.exe starts a second process of itself, then Deno and ffmpeg: a job ends them all at once.
#[cfg(windows)]
impl Group {
    fn of(child: &std::process::Child) -> Group {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: a new unnamed job, limits read from a live struct, a child we own
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32);
            AssignProcessToJobObject(job, child.as_raw_handle() as _);
            Group(job)
        }
    }
}
#[cfg(windows)]
impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: the handle made in `of`, closed once
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

fn program(tools: &Path, name: &str) -> PathBuf {
    tools.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

struct Ask<'a> {
    tools: &'a Path,
    work: &'a Path,
    url: &'a Url,
    quality: &'a str,
    session: Option<&'a Session>,
    cookies: Option<&'a Path>,
    rate: u32,
}

fn arguments(a: &Ask) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = [
        "--ignore-config", "--no-playlist", "--playlist-items", "1", "--newline", "--progress", "--no-color",
        "--encoding", "utf-8", "--windows-filenames", "--no-mtime", "--match-filters", "!is_live",
        "--progress-template",
        "download:WA|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(info.format_id)s|%(info.title)s",
        "-o", "%(title).150B.%(ext)s",
    ]
    .map(Into::into)
    .into();
    let pick: &[&str] = match a.quality {
        "mp3" => &["-f", "ba/b", "-x", "--audio-format", "mp3", "--audio-quality", "0"],
        "720" => &["-S", "res:720,vcodec:h264,acodec:aac", "--merge-output-format", "mp4"],
        "1080" => &["-S", "res:1080,vcodec:h264,acodec:aac", "--merge-output-format", "mp4"],
        _ => &["-S", "res,vcodec:h264,acodec:aac", "--merge-output-format", "mp4"],
    };
    args.extend(pick.iter().map(Into::into));
    let mut with = |flag: &str, value: std::ffi::OsString| args.extend([flag.into(), value]);
    with("--paths", a.work.into());
    with("--cache-dir", a.tools.join("cache").into());
    let mut deno = std::ffi::OsString::from("deno:");
    deno.push(program(a.tools, "deno"));
    with("--js-runtimes", deno);
    with("--ffmpeg-location", program(a.tools, "ffmpeg").into());
    if a.rate > 0 {
        with("--limit-rate", format!("{}K", a.rate).into());
    }
    if let Some(s) = a.session {
        // embedded players often answer only to the page that shows them
        if !s.referrer().is_empty() && s.referrer() != a.url.as_str() {
            with("--referer", s.referrer().into());
        }
        if a.cookies.is_some() && !s.agent().is_empty() {
            with("--user-agent", s.agent().into());
        }
    }
    if let Some(file) = a.cookies {
        with("--cookies", file.into());
    }
    // nothing after this can be read as an option
    args.extend(["--".into(), a.url.as_str().into()]);
    args
}

/// Runs yt-dlp once and returns the finished file it left in `work`.
fn attempt(ask: &Ask, p: &Progress) -> std::result::Result<PathBuf, (&'static str, String)> {
    let plain = |code| (code, String::new());
    let mut command = Command::new(program(ask.tools, "yt-dlp"));
    command.args(arguments(ask)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| plain("tools"))?;
    #[cfg(windows)]
    let group = Group::of(&child);
    let errors = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut text = String::new();
            for line in BufReader::new(e).split(b'\n').map_while(io::Result::ok) {
                let line = String::from_utf8_lossy(&line);
                if line.starts_with("ERROR:") && text.len() < 8192 {
                    text.push_str(line.trim_end());
                    text.push('\n');
                }
            }
            text
        })
    });
    let (send, lines) = mpsc::channel();
    let output = child.stdout.take();
    std::thread::spawn(move || {
        let Some(output) = output else { return };
        for line in BufReader::new(output).split(b'\n').map_while(io::Result::ok) {
            if send.send(String::from_utf8_lossy(&line).trim_end().to_owned()).is_err() {
                return;
            }
        }
    });
    // video and sound arrive one after the other: the earlier ones stay counted
    let (mut base, mut part, mut size) = (0, String::new(), 0);
    let mut live = false;
    loop {
        if p.check().is_err() {
            #[cfg(windows)]
            drop(group);
            let _ = child.kill();
            let _ = child.wait();
            return Err(plain("stopped"));
        }
        match lines.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                if let Some(row) = line.strip_prefix("WA|") {
                    let mut field = row.splitn(5, '|');
                    let mut count = || field.next().and_then(|n| n.parse::<f64>().ok()).map(|n| n as u64);
                    let (done, total, guess) = (count(), count(), count());
                    let format = field.next().unwrap_or_default();
                    if format != part {
                        base += size;
                        part = format.into();
                    }
                    let done = done.unwrap_or(0);
                    size = total.or(guess).unwrap_or(0).max(done);
                    p.stage.store(0, Relaxed);
                    p.bytes.store(base + done, Relaxed);
                    p.total.store(if total.or(guess).is_some() { base + size } else { 0 }, Relaxed);
                    if let Some(title) = field.next().filter(|t| *t != "NA") {
                        title.clone_into(&mut p.name.lock().unwrap());
                    }
                } else if ["[Merger]", "[ExtractAudio]", "[VideoRemuxer]", "[Fixup"].iter().any(|s| line.starts_with(s)) {
                    p.stage.store(STAGE_JOIN, Relaxed);
                } else if line.contains("does not pass filter") {
                    live = true;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().map_err(|_| plain("video"))?;
    let text = errors.and_then(|t| t.join().ok()).unwrap_or_default();
    if !status.success() {
        return Err((classify(&text), reason(&text)));
    }
    finished(ask.work).ok_or_else(|| plain(if live { "live" } else { "novideo" }))
}

/// The largest media file yt-dlp left behind.
fn finished(work: &Path) -> Option<PathBuf> {
    fs::read_dir(work)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|f| {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            MEDIA.contains(&names::file_extension(name).as_str()) && f.symlink_metadata().is_ok_and(|m| m.is_file())
        })
        .max_by_key(|f| f.metadata().map_or(0, |m| m.len()))
}

/// Removed when dropped, so a cookie file never outlives its use.
struct Secret(PathBuf);
impl Drop for Secret {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Downloads the video of `j`'s page and returns the file, still inside the job's own folder. The
/// browser's cookies are used only after the site has asked for a sign-in, and never Google's.
pub(super) fn run(
    downloads: &Path,
    j: &Job,
    p: &Progress,
) -> std::result::Result<PathBuf, (&'static str, String)> {
    let plain = |code| (code, String::new());
    let url = valid(&j.url).map_err(|_| plain("invalid"))?;
    if private_site(&url) && url.path().starts_with("/playlist") {
        return Err(plain("playlist"));
    }
    let part = downloads.join(format!("part-{}", j.id));
    let work = part.join("video");
    safe_dir(&work).map_err(|_| plain("disk"))?;
    let cookies = part.join("cookies.txt");
    // one left by a crash
    let _ = fs::remove_file(&cookies);
    // Only Windows builds are shipped; the tests put the tools in place themselves.
    if cfg!(windows) {
        ensure(downloads, &[&YTDLP, &DENO, &FFMPEG], p).map_err(plain)?;
    }
    p.stage.store(0, Relaxed);
    let tools = tools_dir(downloads);
    let session = Session::open(&j.session);
    let mut ask = Ask {
        tools: &tools,
        work: &work,
        url: &url,
        quality: &j.video,
        session: session.as_ref(),
        cookies: None,
        rate: p.rate,
    };
    let first = attempt(&ask, p);
    let header = session.as_ref().map_or("", |s| s.cookie());
    if !matches!(first, Err(("auth", _))) || header.is_empty() || private_site(&url) {
        return first;
    }
    let _secret = Secret(cookies.clone());
    fs::write(&cookies, netscape(&url, header)).map_err(|_| plain("disk"))?;
    ask.cookies = Some(&cookies);
    attempt(&ask, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn google_and_youtube_cookies_are_never_used() {
        for s in ["https://www.youtube.com/watch?v=a", "https://youtu.be/a", "https://m.youtube.com/shorts/a",
            "https://drive.google.com/x", "https://www.google.com.vn/", "https://www.youtube-nocookie.com/embed/a",
            "https://r1.googlevideo.com/v"] {
            assert!(private_site(&url(s)), "{s}");
        }
        for s in ["https://www.facebook.com/reel/1", "https://notyoutube.com/", "https://google.example.org/"] {
            assert!(!private_site(&url(s)), "{s}");
        }
    }

    #[test]
    fn video_pages_are_told_from_files() {
        for s in ["https://www.youtube.com/watch?v=a", "https://youtu.be/abc", "https://www.tiktok.com/@u/video/1",
            "https://www.facebook.com/watch/?v=1", "https://fb.watch/abc/", "https://v.redd.it/abc"] {
            assert!(platform(&url(s)), "{s}");
        }
        for s in ["https://www.facebook.com/a/photo.jpg", "https://i.redd.it/a.png", "https://example.com/watch",
            "https://github.com/a/b"] {
            assert!(!platform(&url(s)), "{s}");
        }
    }

    #[test]
    fn cookies_are_scoped_to_the_site_of_the_page() {
        let text = netscape(&url("https://www.facebook.com/reel/1"), "a=1; b=x=y; bad");
        assert_eq!(text, "# Netscape HTTP Cookie File\n.facebook.com\tTRUE\t/\tFALSE\t0\ta\t1\n.facebook.com\tTRUE\t/\tFALSE\t0\tb\tx=y\n");
        assert_eq!(registrable("video.vnexpress.com.vn"), "vnexpress.com.vn");
        assert_eq!(registrable("192.168.1.2"), "192.168.1.2");
    }

    #[test]
    fn errors_become_codes_and_lose_their_links() {
        assert_eq!(classify("ERROR: [youtube] a: Sign in to confirm you’re not a bot. Use --cookies"), "blocked");
        assert_eq!(classify("ERROR: [facebook] 1: You must log in to view this video"), "auth");
        assert_eq!(classify("ERROR: Unsupported URL: https://example.com/"), "site");
        assert_eq!(classify("ERROR: This video is DRM protected"), "protected");
        assert_eq!(classify("ERROR: [youtube] a: Video unavailable"), "gone");
        assert_eq!(classify("ERROR: [TikTok] 1: Your IP address is blocked from accessing this post"), "blocked");
        assert_eq!(reason("WARNING: x\nERROR: Unsupported URL: https://example.com/?t=1\n"), "Unsupported URL: …");
    }

    #[test]
    fn the_link_is_the_last_argument_and_the_pick_sets_the_format() {
        let u = url("https://example.com/-x");
        let work = Path::new("work");
        let mut ask = Ask { tools: Path::new("t"), work, url: &u, quality: "mp3", session: None, cookies: None, rate: 512 };
        let args = arguments(&ask);
        assert_eq!(args[args.len() - 2..], ["--", "https://example.com/-x"]);
        assert!(args.iter().any(|a| a == "-x") && args.iter().any(|a| a == "512K"));
        assert!(!args.iter().any(|a| a == "--cookies" || a == "--referer"));
        ask.quality = "720";
        assert!(arguments(&ask).iter().any(|a| a == "res:720,vcodec:h264,acodec:aac"));
    }

    #[test]
    fn unzips_one_entry_from_a_folder() {
        // `a/x.txt` deflated and `a/y.txt` stored, written by Python's zipfile
        let zip = include_bytes!("unzip-test.zip");
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(zip).unwrap();
        let mut out = vec![];
        unzip(&mut file, "x.txt", &mut out).unwrap();
        assert_eq!(out, "winapril\n".repeat(100).as_bytes());
        out.clear();
        unzip(&mut file, "y.txt", &mut out).unwrap();
        assert_eq!(out, b"stored");
        assert!(unzip(&mut file, "z.txt", &mut out).is_err());
    }

    #[test]
    #[ignore = "network: fetches the real Windows tools (~190 MB) from GitHub into WINAPRIL_FETCH_DIR"]
    fn fetches_the_real_tools() {
        let dir = PathBuf::from(std::env::var_os("WINAPRIL_FETCH_DIR").unwrap());
        let p = Progress::new(0);
        ensure(&dir, &[&YTDLP, &DENO, &FFMPEG], &p).unwrap();
        assert!(installed(&dir).is_some_and(|tag| !tag.is_empty()));
    }
}
