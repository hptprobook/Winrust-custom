use super::*;
use std::{
    io::{BufRead, BufReader, Read},
    net::TcpListener,
    thread,
};

#[test]
fn concurrent_queue_and_corruption() {
    let d = tempfile::tempdir().unwrap();
    thread::scope(|s| {
        for i in 0..20 {
            let dir = d.path();
            s.spawn(move || {
                edit(dir, |q| q.add(&format!("https://example.test/{i}.zip"), "")).unwrap();
            });
        }
    });
    let q = edit(d.path(), |q| Ok(q.clone())).unwrap();
    assert_eq!(
        q.jobs.iter().map(|j| j.id).collect::<Vec<_>>(),
        (1..=20).collect::<Vec<_>>()
    );
    fs::write(d.path().join("queue.json"), "{").unwrap();
    assert!(edit(d.path(), |q| q.add("https://example.test/", "")).is_err());
    assert_eq!(fs::read(d.path().join("queue.json")).unwrap(), b"{");
}
#[test]
fn unsafe_urls_and_paths() {
    for s in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://x:y@example.test/a",
        "http://a/\n",
        "blob:https://a/123",
    ] {
        assert!(valid(s).is_err())
    }
    let mut q = Queue::default();
    q.add("https://example.test/../CON.%2f.exe?secret=never", "")
        .unwrap();
    assert_eq!(q.jobs[0].name, "1-CON.bin");
}
#[test]
fn native_replay_and_origin() {
    let d = tempfile::tempdir().unwrap();
    let origin = "chrome-extension://jmcapeanjndnhoahhcdgknkklhlgedoo/";
    let send = |origin: &str, url: &str| -> Result<serde_json::Value> {
        let id = "abcdef0123456789abcdef0123456789";
        let text = serde_json::to_vec(&serde_json::json!({"url":url,"id":id}))?;
        let mut out = vec![];
        native::serve(
            origin,
            d.path(),
            (text.len() as u32)
                .to_le_bytes()
                .as_slice()
                .chain(text.as_slice()),
            &mut out,
        )?;
        assert_eq!(
            u32::from_le_bytes(out[..4].try_into().unwrap()) as usize,
            out.len() - 4
        );
        let v: serde_json::Value = serde_json::from_slice(&out[4..])?;
        assert_eq!(v["id"], id);
        assert!(v.get("url").is_none());
        Ok(v["ok"].clone())
    };
    let url = "https://example.test/a.mp4?sig=test";
    assert!(send("*", url).is_err());
    assert_eq!(send(origin, url).unwrap(), true);
    assert_eq!(send(origin, url).unwrap(), true);
    assert_eq!(send(origin, "https://example.test/b.webm").unwrap(), false);
    assert_eq!(send(origin, "file:///bad.mp4").unwrap(), false);
    assert!(native::serve(origin, d.path(), u32::MAX.to_le_bytes().as_slice(), vec![]).is_err());
    assert_eq!(edit(d.path(), |q| Ok(q.jobs.len())).unwrap(), 1)
}
pub(super) fn server(
    handler: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static,
) -> (String, Arc<AtomicBool>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        while !done.load(Relaxed) {
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = String::new();
                let mut reader = BufReader::new(&stream);
                while !request.ends_with("\r\n\r\n") {
                    if reader.read_line(&mut request).unwrap() == 0 {
                        break;
                    }
                }
                let _ = stream.write_all(&handler(&request));
            } else {
                thread::sleep(Duration::from_millis(2))
            }
        }
    });
    (url, stop, handle)
}
#[test]
fn ranges_resume_revalidate_and_fail_closed() {
    let mode = Arc::new(AtomicU64::new(0));
    let current = mode.clone();
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    let (base, stop, t) = server(move |req| {
        let m = current.load(Relaxed);
        let tag = if m == 1 { "changed" } else { "original" };
        let data = if m == 1 {
            "1234567890123456"
        } else {
            "abcdefghijklmnop"
        };
        let headers = format!("Connection: close\r\nAccept-Ranges: bytes\r\nETag: \"{tag}\"\r\n");
        if req.starts_with("HEAD") {
            return format!("HTTP/1.1 200 OK\r\n{headers}Content-Length: 16\r\n\r\n").into_bytes();
        }
        let req = req.to_ascii_lowercase();
        assert!(req.contains(&format!("if-match: \"{tag}\"")));
        let (l, h) = req
            .lines()
            .find_map(|s| s.strip_prefix("range: bytes="))
            .unwrap()
            .split_once('-')
            .unwrap();
        let (l, h) = (l.parse::<usize>().unwrap(), h.parse::<usize>().unwrap());
        log.lock().unwrap().push(l);
        let status = if m == 2 { 200 } else { 206 };
        let start = if m == 3 { l + 1 } else { l };
        format!("HTTP/1.1 {status} OK\r\n{headers}Content-Range: bytes {start}-{h}/16\r\nContent-Length: {}\r\n\r\n{}",h-l+1,&data[l..=h]).into_bytes()
    });
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let mut q = Queue::default();
    q.add(&format!("{base}/a.zip"), "").unwrap();
    let j = &mut q.jobs[0];
    let run = || transfer::run(dir, &mut j.clone(), &Progress::new(0));
    run().unwrap();
    let dest = dir.join("files").join(&j.name);
    assert_eq!(fs::read(&dest).unwrap(), b"abcdefghijklmnop");
    assert!(run().is_err());
    fs::remove_file(&dest).unwrap();
    fs::write(dir.join("part-1/0"), "ab").unwrap();
    seen.lock().unwrap().clear();
    run().unwrap();
    assert_eq!(*seen.lock().unwrap(), [2]);
    fs::remove_file(&dest).unwrap();
    mode.store(1, Relaxed);
    run().unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"1234567890123456");
    fs::remove_file(&dest).unwrap();
    for m in [2, 3] {
        mode.store(m, Relaxed);
        assert_eq!(run(), Err(Status::Failed));
        assert!(!dest.exists());
    }
    stop.store(true, Relaxed);
    t.join().unwrap();
}
#[test]
fn http_errors_and_cancellation() {
    let (base, stop, t) = server(|_| {
        b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".to_vec()
    });
    let mut q = Queue::default();
    q.add(&base, "").unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        transfer::run(dir.path(), &mut q.jobs[0], &Progress::new(0)),
        Err(Status::Failed)
    );
    let p = Progress::new(0);
    p.stop.store(true, Relaxed);
    assert!(p.check().is_err());
    stop.store(true, Relaxed);
    t.join().unwrap();
}
#[test]
fn controls_are_durable_and_deduplicate_manual_fallback() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let url = "https://example.test/1.mp4?token=private";
    edit(dir, |q| q.add(url, "request-id")).unwrap();
    apply(dir, Action::Paste, Some(url.to_owned())).unwrap();
    let snapshot = || edit(dir, |q| Ok(q.clone())).unwrap();
    assert_eq!(snapshot().jobs.len(), 1);
    apply(dir, Action::Toggle(1), None).unwrap();
    assert_eq!(snapshot().jobs[0].status, Status::Paused);
    apply(dir, Action::Limit, None).unwrap();
    assert_eq!(snapshot().limit, 256);
    apply(dir, Action::Toggle(1), None).unwrap();
    assert_eq!(snapshot().jobs[0].status, Status::Queued);
    apply(dir, Action::Cancel(1), None).unwrap();
    assert_eq!(snapshot().jobs[0].status, Status::Cancelled);
    assert!(
        !fs::read_to_string(dir.join("queue.json"))
            .unwrap()
            .contains("private")
    );
    assert_eq!(edit(dir, |q| q.add(url, "request-id")).unwrap(), 1);
}
#[test]
fn cancel_active_download_before_publication() {
    let (base, stop, t) = server(|req| {
        let mut r =
            b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 262144\r\n\r\n".to_vec();
        if !req.starts_with("HEAD") {
            r.resize(r.len() + 262144, 42)
        }
        r
    });
    let mut q = Queue::default();
    q.add(&base, "").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = Progress::new(256);
    let name = q.jobs[0].name.clone();
    thread::scope(|scope| {
        let worker = scope.spawn(|| transfer::run(dir.path(), &mut q.jobs[0], &p));
        let start = Instant::now();
        while p.bytes.load(Relaxed) == 0 && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(5))
        }
        p.stop.store(true, Relaxed);
        assert!(worker.join().unwrap().is_err());
        assert!(p.bytes.load(Relaxed) > 0);
        assert!(!dir.path().join("files").join(name).exists());
    });
    stop.store(true, Relaxed);
    t.join().unwrap();
}
#[test]
fn balanced_odd_ranges() {
    let (base, stop, t) = server(|req| {
        let headers = "Connection: close\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\n";
        if req.starts_with("HEAD") {
            return format!("HTTP/1.1 200 OK\r\n{headers}Content-Length: 5\r\n\r\n").into_bytes();
        }
        let req = req.to_ascii_lowercase();
        let (l, h) = req
            .lines()
            .find_map(|s| s.strip_prefix("range: bytes="))
            .unwrap()
            .split_once('-')
            .unwrap();
        let (l, h) = (l.parse::<usize>().unwrap(), h.parse::<usize>().unwrap());
        format!("HTTP/1.1 206 OK\r\n{headers}Content-Range: bytes {l}-{h}/5\r\nContent-Length: {}\r\n\r\n{}",h-l+1,&"ABCDE"[l..=h]).into_bytes()
    });
    let mut q = Queue::default();
    q.add(&base, "").unwrap();
    let dir = tempfile::tempdir().unwrap();
    transfer::run(dir.path(), &mut q.jobs[0], &Progress::new(0)).unwrap();
    assert_eq!(
        fs::read(dir.path().join("files").join(&q.jobs[0].name)).unwrap(),
        b"ABCDE"
    );
    stop.store(true, Relaxed);
    t.join().unwrap();
}
#[test]
fn rejects_tampered_names_and_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut q = Queue::default();
    q.add("https://example.invalid/owned.mp4", "").unwrap();
    let mut j = q.jobs[0].clone();
    for name in [
        "1-run.exe",
        "1-../out",
        "1-a:stream",
        "1-back\\slash",
        "1-wrong.mp4",
    ] {
        j.name = name.into();
        assert_eq!(
            transfer::run(dir.path(), &mut j, &Progress::new(0)),
            Err(Status::Failed)
        );
    }
    #[cfg(unix)]
    {
        let other = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), dir.path().join("part-1")).unwrap();
        assert_eq!(
            transfer::run(dir.path(), &mut q.jobs[0], &Progress::new(0)),
            Err(Status::Failed)
        );
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
    }
}
#[test]
fn populated_page_and_tray() {
    use crate::{text::Lang, ui};
    let mut v = ui::View::default();
    for i in 0..7 {
        v.downloads
            .queue
            .add(&format!("https://example.test/{i}.mp4"), "")
            .unwrap();
    }
    v.downloads.queue.jobs[6].status = Status::Choose;
    v.downloads.queue.jobs[6].qualities = vec!["720p".into(), "360p".into()];
    v.downloads.queue.jobs[5].status = Status::Running;
    v.downloads.total = 200;
    v.downloads.bytes = 50;
    v.downloads.speed = 2048;
    for lang in [Lang::Vi, Lang::En] {
        v.settings.language = lang;
        let items = ui::page_items(&v, ui::Page::Downloads);
        assert!(
            items
                .iter()
                .any(|i| i.cmd == Some(ui::Cmd::Downloads(Action::Quality(7))))
        );
        assert!(
            items
                .iter()
                .any(|i| i.cmd == Some(ui::Cmd::Downloads(Action::Page(true))))
        );
        assert!(
            ui::tray_items(&v)
                .0
                .iter()
                .any(|i| i.text.contains("25%") && i.text.contains("2 KiB/s"))
        );
        for (index, item) in items.iter().enumerate() {
            let r = item.rect;
            assert!(r.x + r.w <= ui::WIDTH && r.y + r.h <= ui::HEIGHT);
            for other in items
                .iter()
                .skip(index + 1)
                .filter(|o| o.cmd.is_some() && item.cmd.is_some())
            {
                let s = other.rect;
                assert!(
                    r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y
                );
            }
        }
    }
}
#[test]
fn taskbar_status_has_one_job_and_no_url() {
    let mut q = Queue::default();
    for i in 0..3 {
        q.add(&format!("https://example.test/{i}.zip?secret=never"), "")
            .unwrap();
    }
    q.jobs[0].status = Status::Paused;
    q.jobs[2].status = Status::Running;
    let mut v = View {
        queue: q,
        offset: 0,
        bytes: 5,
        total: 10,
        speed: 7,
        error: false,
        browser: None,
        ..Default::default()
    };
    assert_eq!(
        bar::status(&v),
        "id=3\nstate=running\nname=3-2.zip\nbytes=5\ntotal=10\nspeed=7\nwaiting=1\n"
    );
    v.queue.jobs[2].status = Status::Done;
    v.queue.jobs[1].status = Status::Done;
    assert_eq!(
        bar::status(&v),
        "id=1\nstate=paused\nname=1-0.zip\nbytes=0\ntotal=0\nspeed=0\nwaiting=0\n"
    );
    v.queue.jobs[0].status = Status::Done;
    assert_eq!(bar::status(&v), "");
}

#[test]
fn an_explicit_link_is_queued_once_and_a_bad_one_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    enqueue_in(dir.path(), " https://example.test/a.zip ").unwrap();
    enqueue_in(dir.path(), "https://example.test/a.zip").unwrap();
    assert!(enqueue_in(dir.path(), "file:///c:/a.zip").is_err());
    assert_eq!(edit(dir.path(), |q| Ok(q.jobs.len())).unwrap(), 1);
}

#[test]
fn a_pasted_video_site_link_takes_the_chosen_quality() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    apply(dir, Action::VideoQuality(3), None).unwrap();
    assert!(apply(dir, Action::VideoQuality(9), None).is_err());
    let paste = || apply(dir, Action::Paste, Some("https://www.tiktok.com/@u/video/1".into())).unwrap();
    paste();
    paste();
    let jobs = edit(dir, |q| Ok(q.jobs.clone())).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].video.as_str(), jobs[0].site.as_str(), jobs[0].reload), ("mp3", "tiktok.com", true));
    assert_eq!(jobs[0].link, "https://www.tiktok.com/@u/video/1");
    assert!(jobs[0].name.ends_with(".mp3") && jobs[0].added > 0);
}

#[test]
fn new_files_go_to_the_chosen_folder_and_the_one_for_their_kind() {
    let usual = tempfile::tempdir().unwrap();
    let chosen = tempfile::tempdir().unwrap();
    let mut q = Queue::default();
    let add = |q: &mut Queue, n: &str| {
        q.add_with(&format!("https://example.test/{n}"), "", Add { destination: Some(usual.path()), ..Add::default() }).unwrap();
        q.jobs.last().unwrap().clone()
    };
    assert_eq!(transfer::folder(&add(&mut q, "a.zip")), usual.path().join(names::CATEGORIES[4]));
    q.folder = chosen.path().to_string_lossy().into_owned();
    assert_eq!(transfer::folder(&add(&mut q, "b.mp4")), chosen.path().join(names::CATEGORIES[0]));
    q.flat = true;
    assert_eq!(transfer::folder(&add(&mut q, "c.mp4")), chosen.path());
}

#[test]
fn a_download_can_be_fetched_again_and_removed_without_its_id_coming_back() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    edit(dir, |q| {
        q.add("https://example.test/a.zip", "")?;
        q.add("https://example.test/b.zip?token=private", "")
    })
    .unwrap();
    // waiting already, or a signed link that was not kept
    assert!(apply(dir, Action::Reload(1), None).is_err());
    edit(dir, |q| {
        for j in &mut q.jobs {
            j.status = Status::Done;
            discard_url(j);
        }
        Ok(())
    })
    .unwrap();
    assert!(apply(dir, Action::Reload(2), None).is_err());
    apply(dir, Action::Reload(1), None).unwrap();
    let jobs = edit(dir, |q| Ok(q.jobs.clone())).unwrap();
    assert_eq!((jobs[0].status, jobs[0].url.as_str()), (Status::Queued, "https://example.test/a.zip"));
    fs::create_dir_all(dir.join("part-2")).unwrap();
    apply(dir, Action::Remove(2), None).unwrap();
    assert!(!dir.join("part-2").exists());
    assert_eq!(edit(dir, |q| q.add("https://example.test/c.zip", "")).unwrap(), 3);
    assert!(!fs::read_to_string(dir.join("queue.json")).unwrap().contains("private"));
}

/// A stand-in for yt-dlp that asks for a sign-in, then leaves a file.
#[cfg(unix)]
#[test]
fn a_video_is_saved_and_the_cookie_is_used_only_when_asked_for() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let out = dir.join("out");
    let tools = dir.join("tools");
    fs::create_dir_all(&tools).unwrap();
    let script = r#"#!/bin/sh
for a in "$@"; do
  [ "$prev" = "--paths" ] && work="$a"
  [ "$prev" = "--cookies" ] && cookies="$a"
  prev="$a"
done
if [ -z "$cookies" ]; then echo "ERROR: [x] 1: You must log in to view https://example.test/?t=1" >&2; exit 1; fi
cp "$cookies" "$work/../../seen-cookies"
echo 'WA|3|6|NA|18|A clip'
printf 'movie!' > "$work/A clip.mp4"
"#;
    fs::write(tools.join("yt-dlp"), script).unwrap();
    fs::set_permissions(tools.join("yt-dlp"), fs::Permissions::from_mode(0o755)).unwrap();
    let sealed = session::Session::new(Some("sid=secret".into()), None, None).unwrap().unwrap().seal().unwrap();
    let get = |url: &str| {
        let mut q = Queue::default();
        let options = Add { destination: Some(&out), session: Some(&sealed), video: "best", ..Add::default() };
        q.add_with(url, "", options).unwrap();
        let done = transfer::run(dir, &mut q.jobs[0], &Progress::new(0));
        (done.is_ok(), q.jobs.remove(0))
    };
    let (done, job) = get("https://www.facebook.com/reel/1");
    assert!(done, "{} {}", job.error, job.detail);
    assert_eq!((job.name.as_str(), job.size), ("A clip.mp4", 6));
    assert_eq!(PathBuf::from(&job.file), out.join(names::CATEGORIES[0]).join("A clip.mp4"));
    assert!(fs::read_to_string(dir.join("seen-cookies")).unwrap().contains(".facebook.com\tTRUE\t/\tFALSE\t0\tsid\tsecret"));
    assert!(!dir.join("part-1").join("cookies.txt").exists());
    fs::remove_file(dir.join("seen-cookies")).unwrap();
    // never for Google, whatever is stored with the job
    let (done, job) = get("https://www.youtube.com/watch?v=a");
    assert!(!done);
    assert_eq!((job.error.as_str(), job.detail.as_str()), ("auth", "[x] 1: You must log in to view …"));
    assert!(!dir.join("seen-cookies").exists());
}
