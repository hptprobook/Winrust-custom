//! The browser protocol of version 2, against a synthetic server on this machine.
use super::{tests::server, *};
use serde_json::{Value, json};
use std::{fs, sync::Mutex, sync::atomic::AtomicUsize, sync::atomic::Ordering::Relaxed, time::Duration};

const ORIGIN: &str = "chrome-extension://jmcapeanjndnhoahhcdgknkklhlgedoo/";

fn id(n: u32) -> String {
    format!("{n:032x}")
}

fn ask(dir: &Path, destination: &Path, message: Value) -> Value {
    let text = serde_json::to_vec(&message).unwrap();
    let mut input = (text.len() as u32).to_le_bytes().to_vec();
    input.extend(text);
    let mut out = Vec::new();
    let host = native::Host {
        destination: Some(destination.to_path_buf()),
        launch: &|| {},
        wait: Duration::ZERO,
    };
    native::serve_with(ORIGIN, dir, input.as_slice(), &mut out, &host).unwrap();
    serde_json::from_slice(&out[4..]).unwrap()
}

/// What the running app holds.
fn running(dir: &Path) -> File {
    let f = File::create(dir.join("worker.lock")).unwrap();
    f.lock().unwrap();
    f
}

fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

fn files() -> (
    String,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
) {
    server(|request| {
        let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
        let head = request.starts_with("HEAD");
        let mut out = match path.split('?').next().unwrap_or_default() {
            "/a.zip" => reply("200 OK", "", b"payload"),
            "/login" => reply("401 Unauthorized", "", b""),
            "/mine" if request.to_ascii_lowercase().contains("\r\ncookie: sid=secret\r\n") => {
                reply("200 OK", "", b"private")
            }
            "/mine" => reply("401 Unauthorized", "", b""),
            "/page" => reply("200 OK", "Content-Type: text/html\r\n", b"<html>"),
            "/run" => reply(
                "200 OK",
                "Content-Disposition: attachment; filename=\"x.cmd\"\r\n",
                b"MZ",
            ),
            "/named" => reply(
                "200 OK",
                "Content-Disposition: attachment; filename*=UTF-8''..%2F..%2Fb%C3%A1o%20c%C3%A1o.pdf\r\n",
                b"%PDF",
            ),
            "/hop" => reply("302 Found", "Location: /a.zip\r\n", b""),
            "/loop" => reply("302 Found", "Location: /loop\r\n", b""),
            _ => reply("404 Not Found", "", b""),
        };
        if head && let Some(end) = out.windows(4).position(|w| w == b"\r\n\r\n") {
            out.truncate(end + 4);
        }
        out
    })
}

#[test]
fn ping_reports_the_app_and_keeps_only_a_sane_version() {
    let d = tempfile::tempdir().unwrap();
    let ping = json!({"v":2,"op":"ping","browser":"edge","extension":"0.6.1"});
    assert_eq!(ask(d.path(), d.path(), ping.clone())["app"], false);
    let _app = running(d.path());
    let v = ask(d.path(), d.path(), ping);
    assert_eq!((&v["ok"], &v["app"], &v["version"]), (&json!(true), &json!(true), &json!(env!("CARGO_PKG_VERSION"))));
    ask(d.path(), d.path(), json!({"v":2,"op":"ping","browser":"chrome","extension":"<script>"}));
    let seen = seen::read(d.path());
    assert_eq!(seen.len(), 1);
    assert_eq!(seen["edge"].version, "0.6.1");
    assert_eq!(ask(d.path(), d.path(), json!({"v":3,"op":"ping"}))["error"], "version");
}

#[test]
fn many_links_are_added_once_and_runnable_ones_refused() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    let items = json!([
        {"id": id(1), "url": "https://example.test/a.zip?token=private"},
        {"id": id(2), "url": "https://example.test/setup.BAT"},
        {"id": id(3), "url": "file:///c:/x.zip"},
        {"id": id(4), "url": "https://user:pw@example.test/x.zip"},
    ]);
    let message = json!({"v":2,"op":"add","items":items});
    let first = ask(d.path(), &out, message.clone());
    assert_eq!((&first["added"], &first["rejected"], &first["app"]), (&json!(1), &json!(3), &json!(false)));
    assert!(!first.to_string().contains("private"));
    assert_eq!(ask(d.path(), &out, message)["duplicate"], 1);
    let q = edit(d.path(), |q| Ok(q.clone())).unwrap();
    assert_eq!(q.jobs.len(), 1);
    assert_eq!(q.jobs[0].dir, out.to_string_lossy());
    let bad = ask(d.path(), &out, json!({"v":2,"op":"add","id":id(5),"url":"https://example.test/a.vbs"}));
    assert_eq!((&bad["ok"], &bad["error"]), (&json!(false), &json!("dangerous")));
}

#[test]
fn a_takeover_is_held_until_committed_and_can_be_given_back() {
    let (url, stop, handle) = files();
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    let prepare = |n: u32, path: &str| json!({"v":2,"op":"prepare","id":id(n),"url":format!("{url}{path}"),"size":-1});
    let op = |name: &str, n: u32| json!({"v":2,"op":name,"id":id(n)});
    // nothing to finish it: the browser keeps the download
    assert_eq!(ask(d.path(), &out, prepare(1, "/a.zip"))["error"], "app");
    let _app = running(d.path());
    for (path, error) in [("/login", "auth"), ("/page", "html"), ("/run", "dangerous"), ("/loop", "redirect"), ("/gone", "gone")] {
        assert_eq!(ask(d.path(), &out, prepare(9, path))["error"], error, "{path}");
    }
    assert_eq!(ask(d.path(), &out, prepare(1, "/hop"))["state"], "held");
    // a lost reply: asking again changes nothing
    assert_eq!(ask(d.path(), &out, prepare(1, "/hop"))["state"], "held");
    assert_eq!(ask(d.path(), &out, prepare(2, "/hop"))["error"], "duplicate");
    assert_eq!(ask(d.path(), &out, op("abort", 1))["state"], "missing");
    assert_eq!(ask(d.path(), &out, op("abort", 1))["state"], "missing");
    assert_eq!(ask(d.path(), &out, op("commit", 1))["error"], "missing");
    assert_eq!(ask(d.path(), &out, prepare(3, "/a.zip"))["state"], "held");
    assert_eq!(ask(d.path(), &out, op("commit", 3))["state"], "queued");
    assert_eq!(ask(d.path(), &out, op("commit", 3))["state"], "queued");
    assert_eq!(ask(d.path(), &out, op("abort", 3))["error"], "started");
    assert_eq!(ask(d.path(), &out, op("status", 3))["state"], "queued");
    stop.store(true, Relaxed);
    handle.join().unwrap();
}

#[test]
fn a_sign_in_download_carries_the_cookie_until_it_is_done() {
    let (url, stop, handle) = files();
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let _app = running(d.path());
    let mut prepare = json!({"v":2,"op":"prepare","id":id(1),"url":format!("{url}/mine"),"size":7});
    assert_eq!(ask(d.path(), &out, prepare.clone())["error"], "auth");
    prepare["cookie"] = "sid=secret\r\nX-Bad: 1".into();
    assert_eq!(ask(d.path(), &out, prepare.clone())["error"], "invalid");
    prepare["cookie"] = "sid=secret".into();
    let held = ask(d.path(), &out, prepare);
    assert_eq!(held["state"], "held", "{held}");
    assert!(!held.to_string().contains("secret"));
    let mut job = edit(d.path(), |q| Ok(q.jobs[0].clone())).unwrap();
    assert!(!job.session.is_empty());
    transfer::run(d.path(), &mut job, &Progress::new(0)).unwrap();
    assert_eq!(fs::read(&job.file).unwrap(), b"private");
    discard_url(&mut job);
    assert!(job.session.is_empty());
    stop.store(true, Relaxed);
    handle.join().unwrap();
}

#[test]
fn cookies_stay_with_the_origin_they_were_read_for() {
    let seen = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let log = seen.clone();
    let (other, stop_other, other_handle) = server(move |request| {
        log.lock().unwrap().push(request.to_ascii_lowercase());
        reply("200 OK", "", b"elsewhere")
    });
    let target = format!("Location: {other}/f\r\n");
    let (url, stop, handle) = server(move |_| reply("302 Found", &target, b""));
    let s = session::Session::new(Some("sid=secret".into()), None, Some("Browser".into()))
        .unwrap()
        .unwrap();
    transfer::probe(&Url::parse(&format!("{url}/x")).unwrap(), None, None, Some(&s)).unwrap();
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty() && seen.iter().all(|r| r.contains("user-agent: browser") && !r.contains("secret")));
    stop.store(true, Relaxed);
    stop_other.store(true, Relaxed);
    handle.join().unwrap();
    other_handle.join().unwrap();
}

#[test]
fn a_finished_file_is_named_safely_and_never_overwrites() {
    let (url, stop, handle) = files();
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("báo cáo.pdf"), "mine").unwrap();
    // without sorting, so that both land in the same folder
    let mut q = Queue { flat: true, ..Queue::default() };
    q.add_with(&format!("{url}/named"), "", Add { destination: Some(&out), ..Add::default() }).unwrap();
    let job = &mut q.jobs[0];
    transfer::run(d.path(), job, &Progress::new(0)).unwrap();
    assert_eq!(job.name, "báo cáo (1).pdf");
    assert_eq!(fs::read(out.join("báo cáo.pdf")).unwrap(), b"mine");
    assert_eq!(fs::read(out.join(&job.name)).unwrap(), b"%PDF");
    // a restart between publishing and saving the state
    transfer::run(d.path(), job, &Progress::new(0)).unwrap();
    assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    for (path, error) in [("/run", "dangerous"), ("/login", "auth"), ("/loop", "redirect")] {
        let mut q = Queue::default();
        q.add_with(&format!("{url}{path}"), &id(1), Add { destination: Some(&out), browser: true, ..Add::default() }).unwrap();
        assert!(transfer::run(d.path(), &mut q.jobs[0], &Progress::new(0)).is_err());
        assert_eq!(q.jobs[0].error, error, "{path}");
    }
    assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    stop.store(true, Relaxed);
    handle.join().unwrap();
}

#[test]
fn qualities_come_only_from_open_manifests() {
    let hits = std::sync::Arc::new(AtomicUsize::new(0));
    let (url, stop, handle) = server(move |request| {
        hits.fetch_add(1, Relaxed);
        let path = request.split(' ').nth(1).unwrap_or_default();
        match path {
            "/master.m3u8" => reply("200 OK", "", b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=1280x720\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\nlo.m3u8\n"),
            "/hi.m3u8" | "/lo.m3u8" => reply("200 OK", "", b"#EXTM3U\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n"),
            "/drm.m3u8" => reply("200 OK", "", b"#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://k\"\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n"),
            _ => reply("404 Not Found", "", b""),
        }
    });
    let d = tempfile::tempdir().unwrap();
    let probe = |path: &str| ask(d.path(), d.path(), json!({"v":2,"op":"probe","url":format!("{url}{path}")}));
    let open = probe("/master.m3u8");
    assert_eq!(open["qualities"].as_array().map(Vec::len), Some(2), "{open}");
    let locked = probe("/drm.m3u8");
    assert_eq!(locked["ok"], false, "{locked}");
    assert_eq!(probe("/a.mp4")["error"], "type");
    assert!(!locked.to_string().contains("127.0.0.1"));
    stop.store(true, Relaxed);
    handle.join().unwrap();
}

fn pack(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut out, data).unwrap();
    out.finish().unwrap()
}

#[test]
fn a_body_the_server_gzipped_on_its_own_is_unpacked() {
    let file: Vec<u8> = (0..60_000u32).flat_map(|n| (n % 251).to_le_bytes()).collect();
    let packed = pack(&file);
    let served = packed.clone();
    let ranged = std::sync::Arc::new(AtomicUsize::new(0));
    let seen = ranged.clone();
    let (url, stop, t) = server(move |request| {
        let path = request.split(' ').nth(1).unwrap_or_default();
        if request.to_ascii_lowercase().contains("\r\nrange:") {
            seen.fetch_add(1, Relaxed);
        }
        let encoding = if path == "/br.bin" { "br" } else { "gzip" };
        let kind = if path == "/typed" { "Content-Type: application/x-gzip\r\n" } else { "" };
        // what S3 and CloudFront send for a file stored packed, asked for or not
        let mut out = reply(
            "200 OK",
            &format!("Content-Encoding: {encoding}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\n{kind}"),
            if path == "/cut.exe" { &served[..served.len() / 2] } else { &served },
        );
        if request.starts_with("HEAD") && let Some(end) = out.windows(4).position(|w| w == b"\r\n\r\n") {
            out.truncate(end + 4);
        }
        out
    });
    let d = tempfile::tempdir().unwrap();
    let get = |name: &str| {
        let out = d.path().join(name.replace('/', "_"));
        let mut q = Queue::default();
        q.add_with(&format!("{url}/{name}"), "", Add { destination: Some(&out), ..Add::default() }).unwrap();
        let mut job = q.jobs[0].clone();
        transfer::run(d.path(), &mut job, &Progress::new(0))
            .map(|()| fs::read(&job.file).unwrap())
            .map_err(|_| job.error.clone())
    };
    assert_eq!(get("setup.exe").unwrap(), file);
    // an archive stays packed
    assert_eq!(get("data.tar.gz").unwrap(), packed);
    assert_eq!(get("typed").unwrap(), packed);
    assert_eq!(get("cut.exe").unwrap_err(), "network");
    assert_eq!(get("br.bin").unwrap_err(), "unsupported");
    assert_eq!(ranged.load(Relaxed), 0);
    let probe = |p: &str| transfer::probe(&Url::parse(&format!("{url}/{p}")).unwrap(), None, None, None);
    assert_eq!(probe("setup.exe"), Ok(()));
    assert_eq!(probe("br.bin"), Err("unsupported"));
    stop.store(true, Relaxed);
    t.join().unwrap();
}

#[test]
fn a_video_page_from_the_browser_is_queued_and_never_keeps_a_google_cookie() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("out");
    let _app = running(d.path());
    let video = |n: u32, url: &str, quality: &str| {
        ask(d.path(), &out, json!({"v":2,"op":"video","id":id(n),"url":url,"quality":quality,"name":"Clip","cookie":"sid=secret"}))
    };
    assert_eq!(video(1, "https://www.youtube.com/watch?v=a", "720")["added"], 1);
    assert_eq!(video(2, "https://www.facebook.com/reel/1", "")["added"], 1);
    assert_eq!(video(3, "https://www.facebook.com/reel/1", "")["duplicate"], 1);
    assert_eq!(video(4, "https://www.facebook.com/reel/2", "4k")["error"], "invalid");
    let jobs = edit(d.path(), |q| Ok(q.jobs.clone())).unwrap();
    assert_eq!(jobs.iter().map(|j| (j.video.as_str(), j.session.is_empty())).collect::<Vec<_>>(), [("720", true), ("best", false)]);
    assert!(!fs::read_to_string(d.path().join("queue.json")).unwrap().contains("secret"));
}
