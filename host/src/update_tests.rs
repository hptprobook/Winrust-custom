use super::*;
use std::cell::RefCell;

/// Answers in turn and remembers what was asked.
#[derive(Default)]
struct Mock {
    answers: RefCell<Vec<(u16, Option<String>, Vec<u8>)>>,
    asked: RefCell<Vec<(String, Vec<String>)>>,
}

impl Mock {
    fn then(self, status: u16, body: &[u8]) -> Mock {
        self.answers.borrow_mut().push((status, None, body.to_vec()));
        self
    }
    fn redirect(self, to: &str) -> Mock {
        self.answers.borrow_mut().push((302, Some(to.into()), Vec::new()));
        self
    }
    fn anonymous(&self) -> bool {
        self.asked.borrow().iter().all(|a| a.1 == ["User-Agent", "Accept"])
    }
}

impl Http for Mock {
    fn send(&self, r: &Request, out: &mut dyn Write) -> Result<Response, String> {
        self.asked.borrow_mut().push((r.url.into(), r.headers.iter().map(|h| h.0.to_string()).collect()));
        if self.answers.borrow().is_empty() {
            return Err("offline".into());
        }
        let (status, location, body) = self.answers.borrow_mut().remove(0);
        out.write_all(&body).map_err(|e| e.to_string())?;
        Ok(Response { status, location })
    }
}

const ASSET: &str = "https://api.github.com/repos/hptprobook/Winrust-custom/releases/assets/";

fn release(tag: &str, extra: &str) -> String {
    format!(
        r###"{{"tag_name":"{tag}","body":"## Mới\n- a","html_url":"https://github.com/hptprobook/Winrust-custom/releases/tag/{tag}",{extra}
        "assets":[{{"name":"{INSTALLER}","url":"{ASSET}1"}},{{"name":"{CHECKSUM}","url":"{ASSET}2"}}]}}"###
    )
}

fn sum(data: &[u8]) -> String {
    format!("{}  {INSTALLER}\n", Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect::<String>())
}

fn offered() -> Release {
    pick(&format!("[{}]", release("v9.0.0", "")), "0.2.0", "").unwrap().unwrap()
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("winapril-test-{}-{name}.exe", std::process::id()))
}

#[test]
fn versions_follow_semantic_order() {
    let v = |s| Version::parse(s).unwrap();
    for (low, high) in [("0.2.0", "0.2.1"), ("0.9.0", "0.10.0"), ("0.3.0-beta", "0.3.0"), ("0.3.0-beta.2", "0.3.0-beta.10"), ("0.3.0-alpha", "0.3.0-alpha.1"), ("0.3.0-1", "0.3.0-rc")] {
        assert!(v(low) < v(high), "{low} < {high}");
    }
    assert_eq!(v("v1.2"), v("1.2.0+build"));
    for bad in ["", "latest", "1.2.3.4", "1.x", "1.0.0-"] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
}

#[test]
fn pre_releases_count_drafts_and_skipped_versions_do_not() {
    let list = format!(
        "[{},{},{},{}]",
        release("v0.2.0", ""),
        release("v0.3.0-beta.1", r#""prerelease":true,"#),
        release("v0.9.0", r#""draft":true,"#),
        r#"{"tag_name":"v0.8.0","assets":[]}"#
    );
    let found = pick(&list, "0.2.0", "").unwrap().unwrap();
    assert_eq!((found.version.to_string().as_str(), found.prerelease), ("0.3.0-beta.1", true));
    assert_eq!(pick(&list, "0.2.0", "0.3.0-beta.1").unwrap(), None);
    assert!(pick(&list, "0.2.0", "0.3.0-beta.0").unwrap().is_some());
    assert_eq!(pick(&list, "0.3.0", "").unwrap(), None);
    assert!(pick("{}", "0.2.0", "").is_err());
    let elsewhere = format!("[{}]", release("v1.0.0", "")).replace("api.github.com", "evil.example");
    assert_eq!(pick(&elsewhere, "0.2.0", "").unwrap(), None);
}

#[test]
fn questions_are_anonymous_and_stay_on_github() {
    let http = Mock::default().redirect("https://objects.githubusercontent.com/x?sig=1").then(200, b"[]");
    assert_eq!(check(&http, "0.2.0", ""), Ok(None));
    assert!(http.anonymous() && http.asked.borrow().len() == 2);
    for bad in ["https://evil.example/x", "http://github.com/x", "https://github.com@evil.example/"] {
        let http = Mock::default().redirect(bad).then(200, b"[]");
        assert!(matches!(check(&http, "0.2.0", ""), Err(Error::Answer(_))), "{bad}");
        assert_eq!(http.asked.borrow().len(), 1);
    }
}

#[test]
fn a_rate_limit_is_told_apart() {
    for code in [403, 429] {
        assert_eq!(check(&Mock::default().then(code, b"{}"), "0.2.0", ""), Err(Error::Busy));
    }
    assert!(matches!(check(&Mock::default().then(500, b""), "0.2.0", ""), Err(Error::Answer(_))));
    assert!(matches!(check(&Mock::default(), "0.2.0", ""), Err(Error::Network(_))));
    let target = temp("busy");
    let http = Mock::default().then(200, sum(b"installer").as_bytes()).then(429, b"");
    assert_eq!(download(&http, &offered(), &target, &|_| {}), Err(Error::Busy));
    assert!(!target.exists() && !target.with_extension("part").exists());
}

#[test]
fn only_a_matching_download_is_kept() {
    let target = temp("good");
    let http = Mock::default().then(200, sum(b"installer").as_bytes()).redirect("https://objects.githubusercontent.com/f").then(200, b"installer");
    let mut release = offered();
    release.size = 9;
    let seen = RefCell::new(Vec::new());
    let hash = download(&http, &release, &target, &|p| seen.borrow_mut().push(p)).unwrap();
    assert_eq!(*seen.borrow(), [100]);
    assert!(http.anonymous());
    assert_eq!(std::fs::read(&target).unwrap(), b"installer");
    assert_eq!(verify(&mut std::fs::File::open(&target).unwrap(), &hash), Ok(()));
    std::fs::remove_file(&target).unwrap();
}

#[test]
fn a_checksum_failure_leaves_nothing_to_run() {
    let wrong_hash = sum(b"something else");
    let other_name = sum(b"installer").replace(INSTALLER, "other.exe");
    for (name, sums, status) in [("mismatch", wrong_hash.as_str(), 200), ("name", other_name.as_str(), 200), ("empty", "", 200), ("missing", "", 404)] {
        let target = temp(name);
        std::fs::write(&target, b"an older download").unwrap();
        let http = Mock::default().then(status, sums.as_bytes()).then(200, b"installer");
        assert!(download(&http, &offered(), &target, &|_| {}).is_err(), "{name}");
        assert!(!target.exists() && !target.with_extension("part").exists(), "{name}");
    }
    let target = temp("cut");
    let http = Mock::default().then(200, sum(b"installer").as_bytes()).then(200, b"insta");
    assert_eq!(download(&http, &offered(), &target, &|_| {}), Err(Error::Checksum));
    assert!(!target.exists());
}

#[test]
fn checks_are_owed_at_start_and_daily() {
    let now = SystemTime::UNIX_EPOCH + INTERVAL * 100;
    assert!(due(None, now));
    assert!(!due(Some(now - INTERVAL + Duration::from_secs(1)), now));
    assert!(due(Some(now - INTERVAL), now));
    assert!(due(Some(now + Duration::from_secs(60)), now));
}

#[test]
fn notes_are_wrapped_and_cut() {
    assert_eq!(lines("## A\n\n**bold** b", 40, 5), ["A", "bold b"]);
    assert_eq!(lines("one two three four", 9, 2), ["one two", "three …"]);
}
