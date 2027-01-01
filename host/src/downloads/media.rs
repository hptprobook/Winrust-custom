use super::transfer::{copy, get, gzipped, plain};
use super::*;
use std::{
    io::Read,
    process::{Command, Stdio},
};
use ureq::Agent;
pub(super) type Media<T> = std::result::Result<T, Status>;
use Status::{Failed, Unsupported};
struct Track {
    label: String,
    urls: Vec<Url>,
}
pub(super) fn link(base: &Url, s: &str) -> Media<Url> {
    let u = base.join(s).map_err(|_| Unsupported)?;
    if s.is_empty()
        || u.as_str().len() > 4096
        || u.origin() != base.origin()
        || valid(u.as_str()).is_err()
    {
        return Err(Unsupported);
    }
    Ok(u)
}
/// Redirects of a manifest or segment stay on its own site.
fn same_site(a: &Agent, u: &Url) -> Media<(Url, ureq::http::Response<ureq::Body>)> {
    let (last, r) = get(a, u).map_err(|_| Failed)?;
    if last.origin() != u.origin() {
        return Err(Unsupported);
    }
    Ok((last, r))
}
fn manifest(a: &Agent, u: &Url, p: &Progress) -> Media<String> {
    let mut r = same_site(a, u)?.1;
    let mut data = Vec::new();
    let mut reader = plain(&mut r).take(1_048_577);
    let mut buf = [0; 8192];
    loop {
        p.check().map_err(|_| Failed)?;
        let n = reader.read(&mut buf).map_err(|_| Failed)?;
        if n == 0 {
            break;
        }
        p.limit.consume(n);
        data.extend_from_slice(&buf[..n])
    }
    if data.len() > 1_048_576 {
        return Err(Unsupported);
    }
    String::from_utf8(data).map_err(|_| Unsupported)
}
fn choose(mut tracks: Vec<Track>, j: &mut Job) -> Media<Track> {
    if tracks.is_empty() || tracks.len() > 100 {
        return Err(Unsupported);
    }
    let names: Vec<_> = tracks.iter().map(|t| t.label.clone()).collect();
    if tracks.len() > 1 && (!j.selected || names != j.qualities || j.choice >= tracks.len()) {
        j.qualities = names;
        j.choice = 0;
        return Err(Status::Choose);
    }
    Ok(tracks.swap_remove(if tracks.len() == 1 { 0 } else { j.choice }))
}
fn attr<'a>(line: &'a str, k: &str) -> Option<&'a str> {
    line.split_once(':')?.1.split(',').find_map(|x| {
        let (name, v) = x.trim().split_once('=')?;
        (name == k).then(|| v.trim_matches('"'))
    })
}
fn hls_list(base: &Url, text: &str) -> Media<Vec<Url>> {
    if !text.starts_with("#EXTM3U")
        || !text.lines().any(|l| l.trim() == "#EXT-X-ENDLIST")
        || [
            "#EXT-X-KEY",
            "#EXT-X-SESSION-KEY",
            "#EXT-X-BYTERANGE",
            "#EXT-X-DISCONTINUITY",
            "#EXT-X-STREAM-INF",
            "#EXT-X-PART",
            "BYTERANGE=",
        ]
        .iter()
        .any(|x| text.contains(x))
    {
        return Err(Unsupported);
    }
    let mut urls = vec![];
    for l in text.lines().map(str::trim) {
        if urls.len() > 20000 {
            return Err(Unsupported);
        }
        if l.starts_with("#EXT-X-MAP:") {
            urls.push(link(base, attr(l, "URI").ok_or(Unsupported)?)?)
        } else if !l.starts_with('#') && !l.is_empty() {
            urls.push(link(base, l)?)
        }
    }
    if urls.is_empty() || urls.len() > 20000 {
        return Err(Unsupported);
    }
    Ok(urls)
}
fn hls(a: &Agent, u: &Url, text: &str, j: &mut Job, p: &Progress) -> Media<Vec<Vec<Url>>> {
    if !text.contains("#EXT-X-STREAM-INF:") {
        return Ok(vec![hls_list(u, text)?]);
    }
    if !text.starts_with("#EXTM3U")
        || text.contains("#EXT-X-SESSION-KEY")
        || text.contains("#EXT-X-KEY")
    {
        return Err(Unsupported);
    }
    let mut variants = vec![];
    let mut lines = text.lines().map(str::trim);
    while let Some(l) = lines.next() {
        if !l.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        if variants.len() >= 100 {
            return Err(Unsupported);
        }
        let mut urls = vec![link(u, lines.next().ok_or(Unsupported)?)?];
        if let Some(group) = attr(l, "AUDIO") {
            let audio = text
                .lines()
                .find(|s| {
                    s.starts_with("#EXT-X-MEDIA:")
                        && attr(s, "TYPE") == Some("AUDIO")
                        && attr(s, "GROUP-ID") == Some(group)
                })
                .ok_or(Unsupported)?;
            if let Some(uri) = attr(audio, "URI") {
                urls.push(link(u, uri)?)
            }
        }
        let rate = attr(l, "BANDWIDTH")
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or(Unsupported)?;
        let h = attr(l, "RESOLUTION").and_then(|s| s.split_once('x')?.1.parse::<u32>().ok());
        variants.push(Track {
            label: h.map_or_else(|| format!("{} kbps", rate / 1000), |n| format!("{n}p")),
            urls,
        })
    }
    choose(variants, j)?
        .urls
        .into_iter()
        .map(|base| hls_list(&base, &manifest(a, &base, p)?))
        .collect()
}
fn dash(u: &Url, text: &str, j: &mut Job) -> Media<Vec<Vec<Url>>> {
    let d = roxmltree::Document::parse(text).map_err(|_| Unsupported)?;
    let root = d.root_element();
    if !root.has_tag_name("MPD")
        || root.attribute("type").unwrap_or("static") != "static"
        || root.descendants().any(|n| {
            matches!(n.tag_name().name(), "ContentProtection" | "SegmentBase")
                || n.has_attribute("mediaRange")
                || n.has_attribute("range")
        })
        || root
            .descendants()
            .filter(|n| n.has_tag_name("Period"))
            .count()
            != 1
    {
        return Err(Unsupported);
    }
    let mut video = vec![];
    let mut audio = vec![];
    let mut remaining = 40000;
    for r in root
        .descendants()
        .filter(|n| n.has_tag_name("Representation"))
    {
        let mut base = u.clone();
        let mut list = None;
        let mut kind = "";
        let mut template = None;
        let chain: Vec<_> = r.ancestors().filter(|n| n.is_element()).collect();
        for n in chain.into_iter().rev() {
            if let Some(v) = n.attribute("contentType").or(n.attribute("mimeType")) {
                kind = v
            }
            if let Some(b) = n.children().find(|c| c.has_tag_name("BaseURL")) {
                base = link(&base, b.text().ok_or(Unsupported)?.trim())?
            }
            if let Some(t) = n.children().find(|c| c.has_tag_name("SegmentTemplate")) {
                template = Some(t)
            }
            if let Some(l) = n.children().find(|c| c.has_tag_name("SegmentList")) {
                list = Some(l)
            }
        }
        let mut urls = vec![];
        if kind.starts_with("audio") && !audio.is_empty() {
            continue;
        }
        if !kind.starts_with("audio") && !kind.starts_with("video") {
            continue;
        }
        if video.len() > 100 || remaining == 0 {
            return Err(Unsupported);
        }
        if let Some(t) = template {
            urls = super::timeline::expand(&base, r, t)?
        } else if let Some(l) = list {
            for seg in l.children().filter(|c| c.is_element()) {
                let key = match seg.tag_name().name() {
                    "Initialization" => "sourceURL",
                    "SegmentURL" => "media",
                    _ => continue,
                };
                urls.push(link(&base, seg.attribute(key).ok_or(Unsupported)?)?);
            }
        } else if base != *u {
            urls.push(base)
        } else {
            return Err(Unsupported);
        }
        if urls.is_empty() || urls.len() > 20000 || urls.len() > remaining {
            return Err(Unsupported);
        }
        remaining -= urls.len();
        let label = r
            .attribute("height")
            .and_then(|x| x.parse::<u32>().ok())
            .map_or_else(
                || {
                    format!(
                        "{} kbps",
                        r.attribute("bandwidth")
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0)
                            / 1000
                    )
                },
                |n| format!("{n}p"),
            );
        if kind.starts_with("video") {
            video.push(Track { label, urls })
        } else if kind.starts_with("audio") && audio.is_empty() {
            audio = urls
        }
    }
    let mut tracks = vec![choose(video, j)?.urls];
    if !audio.is_empty() {
        tracks.push(audio)
    }
    Ok(tracks)
}
fn mux(exe: &Path, inputs: &[PathBuf], out: &Path, p: &Progress) -> Media<()> {
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c.args(["-nostdin", "-v", "error", "-y"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for file in inputs {
        c.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "mov,mpegts,matroska,webm,aac",
            "-i",
        ])
        .arg(file);
    }
    c.args([
        "-map",
        "0:v:0",
        "-map",
        if inputs.len() == 2 { "1:a:0" } else { "0:a?" },
        "-c",
        "copy",
    ])
    .arg(out);
    let mut child = c.spawn().map_err(|_| Status::Muxer)?;
    let start = Instant::now();
    loop {
        if p.check().is_err() || start.elapsed() > Duration::from_secs(3600) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Failed);
        }
        match child.try_wait() {
            Ok(Some(s)) => return if s.success() { Ok(()) } else { Err(Failed) },
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failed);
            }
        }
    }
}
pub(super) fn download(
    a: &Agent,
    u: &Url,
    path: &Path,
    out: &Path,
    j: &mut Job,
    p: &Progress,
) -> Media<()> {
    let mut exe = std::env::current_exe()
        .map_err(|_| Status::Muxer)?
        .with_file_name("ffmpeg.exe");
    if !exe.is_file()
        && let Some(downloads) = path.parent()
    {
        exe = super::video::muxer(downloads, p);
        p.check().map_err(|_| Status::Failed)?;
    }
    download_with(a, u, path, out, j, p, &exe)
}
fn download_with(
    a: &Agent,
    u: &Url,
    path: &Path,
    out: &Path,
    j: &mut Job,
    p: &Progress,
    exe: &Path,
) -> Media<()> {
    let text = manifest(a, u, p)?;
    let tracks = if extension(u) == "mpd" {
        dash(u, &text, j)?
    } else {
        hls(a, u, &text, j, p)?
    };

    if !exe.is_file() && tracks.len() != 1 {
        return Err(Status::Muxer);
    }
    let mut inputs = vec![];
    for (i, urls) in tracks.iter().enumerate() {
        let file = path.join(format!("track{i}"));
        let mut f = File::create(&file).map_err(|_| Failed)?;
        for url in urls {
            p.check().map_err(|_| Failed)?;
            let r = same_site(a, url)?.1;
            let unpack = gzipped(&r) == Ok(true);
            copy(r, &mut f, p, None, unpack).map_err(|_| Failed)?
        }
        inputs.push(file)
    }
    if !exe.is_file() {
        let mut header = [0; 12];
        File::open(&inputs[0])
            .and_then(|mut f| f.read_exact(&mut header))
            .map_err(|_| Failed)?;
        let ext = if &header[4..8] == b"ftyp" {
            "mp4"
        } else if header[0] == 0x47 {
            "ts"
        } else if header.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            "webm"
        } else {
            return Err(Status::Muxer);
        };
        j.name = format!("{}.{ext}", stem(&j.name));
        return fs::rename(&inputs[0], out).map_err(|_| Failed);
    }
    j.name = format!("{}.mkv", stem(&j.name));
    mux(exe, &inputs, out, p)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}
/// The qualities a page may offer, after the manifest and its first variant pass every check.
/// A list of one entry or none means there is nothing to choose.
pub(super) fn variants(u: &Url) -> std::result::Result<Vec<String>, &'static str> {
    let a = super::transfer::client();
    let p = Progress::new(0);
    let reason = |s: Status| if s == Failed { "network" } else { "unsupported" };
    let text = manifest(&a, u, &p).map_err(reason)?;
    if ["#EXT-X-KEY", "#EXT-X-SESSION-KEY", "ContentProtection"]
        .iter()
        .any(|x| text.contains(x))
    {
        return Err("protected");
    }
    let mut j = Job::probe();
    let parse = |j: &mut Job| {
        if extension(u) == "mpd" {
            dash(u, &text, j)
        } else {
            hls(&a, u, &text, j, &p)
        }
    };
    match parse(&mut j) {
        Ok(_) => Ok(vec![]),
        Err(Status::Choose) => {
            j.selected = true;
            parse(&mut j).map_err(reason)?;
            Ok(j.qualities)
        }
        Err(e) => Err(reason(e)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn job() -> Job {
        let mut q = Queue::default();
        q.add("https://example.test/v.mpd", "").unwrap();
        q.jobs.pop().unwrap()
    }
    #[test]
    fn reject_encryption_live_external_and_malformed() {
        let u = valid(&job().url).unwrap();
        for body in [
            "#EXTM3U\na.ts",
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\na.ts\n#EXT-X-ENDLIST",
            "#EXTM3U\nfile:///a.ts\n#EXT-X-ENDLIST",
            "#EXTM3U\nhttps://elsewhere.test/a.ts\n#EXT-X-ENDLIST",
        ] {
            assert!(hls_list(&u, body).is_err())
        }
        for xml in [
            "<MPD type='dynamic'/>",
            "<MPD><Period><ContentProtection/></Period></MPD>",
            "<!DOCTYPE test><MPD/>",
        ] {
            assert!(dash(&u, xml, &mut job()).is_err())
        }
    }
    #[test]
    fn quality_and_tracks() {
        let u = valid(&job().url).unwrap();
        let mut j = job();
        let xml = "<MPD><Period><AdaptationSet contentType='video'><Representation height='360'><BaseURL>lo.mp4</BaseURL></Representation><Representation height='720'><SegmentList><Initialization sourceURL='init.mp4'/><SegmentURL media='hi.m4s'/></SegmentList></Representation></AdaptationSet><AdaptationSet contentType='audio'><Representation><BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>";
        assert_eq!(dash(&u, xml, &mut j), Err(Status::Choose));
        assert_eq!(j.qualities, ["360p", "720p"]);
        j.choice = 1;
        j.selected = true;
        let tracks = dash(&u, xml, &mut j).unwrap();
        assert_eq!(tracks[0][1].path(), "/hi.m4s");
        assert_eq!(tracks[1][0].path(), "/a.mp4");
        let text = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100000,RESOLUTION=640x360\nlo.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=1280x720\nhi.m3u8";
        assert_eq!(
            hls(&transfer::client(), &u, text, &mut job(), &Progress::new(0)),
            Err(Status::Choose)
        );
    }
    #[test]
    fn finite_timeline() {
        let xml = r#"<MPD><Period><AdaptationSet contentType="video"><SegmentTemplate initialization="init-$RepresentationID$.mp4" media="p-$Number%05d$-$Time$.m4s"><SegmentTimeline><S t="1" d="3" r="1"/></SegmentTimeline></SegmentTemplate><Representation id="a"/></AdaptationSet></Period></MPD>"#;
        let u = valid(&job().url).unwrap();
        let tracks = dash(&u, xml, &mut job()).unwrap();
        assert_eq!(tracks[0][2].path(), "/p-00002-4.m4s");
        assert!(dash(&u, &xml.replace("r=\"1\"", "r=\"-1\""), &mut job()).is_err());
    }
    #[test]
    fn missing_muxer() {
        assert_eq!(
            mux(
                Path::new("/nonexistent/ffmpeg.exe"),
                &[],
                Path::new("unused"),
                &Progress::new(0)
            ),
            Err(Status::Muxer)
        );
    }
    #[test]
    #[ignore = "set WINAPRIL_TEST_FFMPEG to a local test executable"]
    fn silent_outputs() {
        let exe = PathBuf::from(std::env::var_os("WINAPRIL_TEST_FFMPEG").unwrap());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path();
        for (args, file) in [
            ("color=blue:s=160x90:r=10", "video.mp4"),
            ("anullsrc=r=44100:cl=stereo", "audio.m4a"),
            ("color=red:s=160x90:r=10", "part.ts"),
        ] {
            assert!(
                Command::new(&exe)
                    .args(["-v", "error", "-f", "lavfi", "-i", args, "-t", "1"])
                    .arg(path.join(file))
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let data = path.to_owned();
        let (base, stop, t) = crate::downloads::tests::server(move |req| {
            let file = req.split_whitespace().nth(1).unwrap();
            let body=match file{
 "/video.mpd"=>b"<MPD><Period><AdaptationSet contentType='video'><Representation><BaseURL>video.mp4</BaseURL></Representation></AdaptationSet><AdaptationSet contentType='audio'><Representation><BaseURL>audio.m4a</BaseURL></Representation></AdaptationSet></Period></MPD>".to_vec(),
 "/video.m3u8"=>b"#EXTM3U\n#EXTINF:1,\npart.ts\n#EXT-X-ENDLIST".to_vec(),
 "/part.ts"|"/video.mp4"|"/audio.m4a"=>fs::read(data.join(&file[1..])).unwrap(),_=>panic!()};
            let mut res = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .into_bytes();
            res.extend(body);
            res
        });
        for ext in ["mpd", "m3u8"] {
            let u = valid(&format!("{base}/video.{ext}")).unwrap();
            let out = path.join(format!("{ext}.mkv"));
            download_with(
                &transfer::client(),
                &u,
                path,
                &out,
                &mut job(),
                &Progress::new(0),
                &exe,
            )
            .unwrap();
            let mut c = Command::new(&exe);
            c.args(["-v", "error", "-xerror", "-i"])
                .arg(out)
                .args(["-map", "0:v:0"]);
            if ext == "mpd" {
                c.args(["-map", "0:a:0"]);
            }
            assert!(c.args(["-f", "null", "-"]).status().unwrap().success());
        }
        let mut j = job();
        let missing = path.join("absent.exe");
        let u = valid(&format!("{base}/video.m3u8")).unwrap();
        download_with(
            &transfer::client(),
            &u,
            path,
            &path.join("plain.ts"),
            &mut j,
            &Progress::new(0),
            &missing,
        )
        .unwrap();
        assert!(j.name.ends_with(".ts"));
        assert_eq!(
            fs::read(path.join("plain.ts")).unwrap(),
            fs::read(path.join("part.ts")).unwrap()
        );
        let u = valid(&format!("{base}/video.mpd")).unwrap();
        assert_eq!(
            download_with(
                &transfer::client(),
                &u,
                path,
                &path.join("plain.mkv"),
                &mut j,
                &Progress::new(0),
                &missing
            ),
            Err(Status::Muxer)
        );
        let p = Progress::new(0);
        p.stop.store(true, Relaxed);
        assert_eq!(
            mux(
                &exe,
                &[path.join("video.mp4")],
                &path.join("cancel.mkv"),
                &p
            ),
            Err(Failed)
        );
        stop.store(true, Relaxed);
        t.join().unwrap();
    }
}
