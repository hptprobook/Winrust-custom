use super::{popup::{self, Filter, Model}, *};
use std::path::PathBuf;

/// Stands in for DPAPI: reversible, unreadable as text, and it notices a changed byte.
#[derive(Clone, Copy)]
struct Fake;

impl Seal for Fake {
    fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        let sum = plain.iter().fold(0u8, |a, b| a.wrapping_add(*b));
        Some(b"FAKE".iter().copied().chain([sum]).chain(plain.iter().map(|b| b ^ 0xA5)).collect())
    }
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (sum, body) = sealed.strip_prefix(b"FAKE")?.split_first()?;
        let plain: Vec<u8> = body.iter().map(|b| b ^ 0xA5).collect();
        (plain.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == *sum).then_some(plain)
    }
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("winapril-clip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Dir(dir)
    }
    fn open(&self, limits: Limits, now: u64) -> Store<Fake> {
        Store::open(&self.0, Fake, limits, now).unwrap()
    }
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const DAY: u64 = 86400;

fn text(s: &str) -> Clip {
    Clip::Text(s.into())
}

fn image(mark: u8, bytes: usize) -> Clip {
    Clip::Image { data: vec![mark; bytes], raw_len: 400, width: 10, height: 10, digest: [mark; 32], thumb: Thumb { width: 1, height: 1, pixels: vec![mark; 4] } }
}

fn previews(s: &Store<Fake>) -> Vec<&str> {
    s.entries().iter().map(|e| e.preview.as_str()).collect()
}

#[test]
fn entries_come_back_after_a_restart_and_nothing_is_plain_on_disk() {
    let dir = Dir::new("restart");
    let mut s = dir.open(Limits::default(), 100);
    let a = s.add(&text("mật khẩu riêng"), 100).unwrap();
    let b = s.add(&Clip::Files(vec![r"C:\bí mật\a.txt".into()]), 101).unwrap();
    let c = s.add(&image(7, 50), 102).unwrap();
    s.set_pinned(a, true, 103).unwrap();
    let mut s = dir.open(Limits::default(), 104);
    assert_eq!(s.entries().iter().map(|e| (e.id, e.pinned)).collect::<Vec<_>>(), [(c, false), (b, false), (a, true)]);
    assert_eq!(s.load(a).unwrap(), text("mật khẩu riêng"));
    assert_eq!(s.load(b).unwrap(), Clip::Files(vec![r"C:\bí mật\a.txt".into()]));
    assert!(matches!(s.load(c).unwrap(), Clip::Image { data, raw_len: 400, width: 10, .. } if data == vec![7; 50]));
    assert_eq!(s.thumb(c).unwrap().pixels, [7; 4]);
    for name in dir.files() {
        let raw = std::fs::read(dir.0.join(name)).unwrap();
        assert!(raw.starts_with(b"FAKE"));
        assert!(!String::from_utf8_lossy(&raw).contains("khẩu"));
    }
}

#[test]
fn a_repeat_moves_up_and_keeps_its_pin() {
    let dir = Dir::new("repeat");
    let mut s = dir.open(Limits::default(), 0);
    let a = s.add(&text("one"), 1).unwrap();
    s.add(&text("two"), 2).unwrap();
    s.set_pinned(a, true, 2).unwrap();
    assert_eq!(s.add(&text("one"), 3).unwrap(), a);
    assert_eq!(previews(&s), ["one", "two"]);
    assert!(s.get(a).unwrap().pinned && s.get(a).unwrap().used == 3);
    s.add(&image(1, 10), 4).unwrap();
    s.add(&image(1, 10), 5).unwrap();
    assert_eq!(s.entries().len(), 3);
}

#[test]
fn the_entry_and_byte_limits_drop_the_oldest_unpinned() {
    let dir = Dir::new("quota");
    let mut s = dir.open(Limits { entries: 3, ..Limits::default() }, 0);
    let first = s.add(&text("1"), 1).unwrap();
    s.set_pinned(first, true, 1).unwrap();
    for (i, t) in ["2", "3", "4"].iter().enumerate() {
        s.add(&text(t), 2 + i as u64).unwrap();
    }
    assert_eq!(previews(&s), ["4", "3", "1"]);
    assert_eq!(dir.files().len(), 4, "the dropped record is gone");

    // the same two entries in three stores: their size on disk is the same each time
    let two = |name: &str, bytes: u64| {
        let dir = Dir::new(name);
        let mut s = dir.open(Limits { bytes, ..Limits::default() }, 0);
        let one = s.add(&image(1, 1000), 1).unwrap();
        s.add(&image(2, 1000), 2).unwrap();
        (dir, s, one)
    };
    let both = two("measure", MAX_BYTES).1.used_bytes();
    assert_eq!(two("over", both - 1).1.entries().len(), 1, "one byte short of two");
    let (dir, mut s, one) = two("bytes", both);
    assert_eq!(s.entries().len(), 2, "exactly two fit");
    s.add(&image(3, 1000), 3).unwrap();
    assert_eq!(s.entries().len(), 2);
    assert!(s.get(one).is_none());
    // pins take the room: a newcomer is refused and nothing is lost
    for id in s.entries().iter().map(|e| e.id).collect::<Vec<_>>() {
        s.set_pinned(id, true, 4).unwrap();
    }
    assert_eq!(s.add(&image(4, 1000), 5), Err(Error::Full));
    assert_eq!(s.entries().len(), 2);
    assert_eq!(dir.files().len(), 5);
}

#[test]
fn pins_are_limited_in_number_and_size() {
    let dir = Dir::new("pins");
    let mut s = dir.open(Limits { pins: 1, ..Limits::default() }, 0);
    let a = s.add(&text("a"), 1).unwrap();
    let b = s.add(&text("b"), 2).unwrap();
    s.set_pinned(a, true, 2).unwrap();
    assert_eq!(s.set_pinned(b, true, 2), Err(Error::PinLimit));
    let size = s.get(a).unwrap().bytes;
    let mut s = dir.open(Limits { pin_bytes: size + 1, ..Limits::default() }, 2);
    assert_eq!(s.set_pinned(b, true, 2), Err(Error::PinLimit));
}

#[test]
fn the_kind_limits_are_exact() {
    let dir = Dir::new("kinds");
    let mut s = dir.open(Limits::default(), 0);
    // two UTF-16 units each: half a million of them is the limit
    assert!(s.add(&text(&"😀".repeat(MAX_TEXT_UNITS / 2)), 1).is_ok());
    assert_eq!(s.add(&text(&("😀".repeat(MAX_TEXT_UNITS / 2) + "a")), 1), Err(Error::Rejected));
    assert_eq!(s.add(&text(" \n\t"), 1), Err(Error::Rejected));
    assert!(s.add(&Clip::Files(vec!["a".into(); MAX_FILES]), 1).is_ok());
    assert_eq!(s.add(&Clip::Files(vec!["a".into(); MAX_FILES + 1]), 1), Err(Error::Rejected));
    assert!(s.add(&image(1, MAX_IMAGE_BYTES), 1).is_ok());
    assert_eq!(s.add(&image(2, MAX_IMAGE_BYTES + 1), 1), Err(Error::Rejected));
    let Clip::Image { data, width, height, digest, thumb, .. } = image(3, 8) else { unreachable!() };
    assert_eq!(s.add(&Clip::Image { data, raw_len: MAX_RAW_IMAGE_BYTES as u64 + 1, width, height, digest, thumb }, 1), Err(Error::Rejected));
}

#[test]
fn old_entries_expire_but_pins_stay_and_a_wrong_clock_cannot_keep_them() {
    let dir = Dir::new("expiry");
    let mut s = dir.open(Limits::default(), 0);
    let old = s.add(&text("old"), 10 * DAY).unwrap();
    let pin = s.add(&text("pin"), 10 * DAY).unwrap();
    s.set_pinned(pin, true, 10 * DAY).unwrap();
    assert!(!s.expire(40 * DAY - 1).unwrap());
    assert!(s.expire(40 * DAY).unwrap());
    assert!(s.get(old).is_none() && s.get(pin).is_some());
    // letting a pin go starts its 30 days
    s.set_pinned(pin, false, 400 * DAY).unwrap();
    assert!(!s.expire(429 * DAY).unwrap());
    assert!(s.expire(431 * DAY).unwrap());
    // copied while the clock was years ahead, then the clock was put right
    s.add(&text("future"), 5000 * DAY).unwrap();
    assert!(s.expire(500 * DAY).unwrap(), "its time is brought back to now");
    assert!(s.expire(530 * DAY).unwrap());
    assert!(s.entries().is_empty());
    assert_eq!(dir.files(), ["index.bin"]);
}

#[test]
fn a_damaged_index_is_set_aside_not_overwritten() {
    let dir = Dir::new("damaged");
    let mut s = dir.open(Limits::default(), 0);
    let a = s.add(&text("keep me"), 1).unwrap();
    let record = std::fs::read(dir.0.join(format!("{a}.rec"))).unwrap();
    std::fs::write(dir.0.join("index.bin"), b"garbage").unwrap();
    let mut s = dir.open(Limits::default(), 2);
    assert!(s.set_aside && s.entries().is_empty());
    assert_eq!(std::fs::read(dir.0.join("damaged-2/index.bin")).unwrap(), b"garbage");
    assert_eq!(std::fs::read(dir.0.join(format!("damaged-2/{a}.rec"))).unwrap(), record);
    s.add(&text("new"), 3).unwrap();
    s.clear(false).unwrap();
    assert!(dir.0.join("damaged-2").exists());
    s.clear(true).unwrap();
    assert_eq!(dir.files(), ["index.bin"]);
    // an index that is gone while records are there is not a reason to delete them
    s.add(&text("again"), 4).unwrap();
    std::fs::remove_file(dir.0.join("index.bin")).unwrap();
    assert!(dir.open(Limits::default(), 5).set_aside);
}

#[test]
fn a_damaged_record_leaves_the_list_and_stays_on_disk() {
    let dir = Dir::new("record");
    let mut s = dir.open(Limits::default(), 0);
    let a = s.add(&text("one"), 1).unwrap();
    std::fs::write(dir.0.join(format!("{a}.rec")), b"FAKE\0junk").unwrap();
    assert_eq!(s.load(a), Err(Error::Missing));
    assert!(s.entries().is_empty());
    assert!(dir.0.join(format!("{a}.rec.damaged")).exists());
    s.clear(true).unwrap();
    assert_eq!(dir.files(), ["index.bin"]);
}

#[test]
fn leftovers_of_a_crash_are_removed() {
    let dir = Dir::new("orphans");
    let mut s = dir.open(Limits::default(), 0);
    s.add(&text("one"), 1).unwrap();
    std::fs::write(dir.0.join("99.rec"), b"x").unwrap();
    std::fs::write(dir.0.join("index.tmp"), b"x").unwrap();
    std::fs::write(dir.0.join("notes.txt"), b"x").unwrap();
    dir.open(Limits::default(), 2);
    assert_eq!(dir.files(), ["1.rec", "index.bin", "notes.txt"]);
}

#[test]
fn without_encryption_nothing_is_written() {
    struct Broken;
    impl Seal for Broken {
        fn seal(&self, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
        fn open(&self, _: &[u8]) -> Option<Vec<u8>> {
            None
        }
    }
    let dir = Dir::new("noseal");
    let mut s = Store::open(&dir.0, Broken, Limits::default(), 0).unwrap();
    assert_eq!(s.add(&text("secret"), 1), Err(Error::Seal));
    assert!(dir.files().is_empty() && s.entries().is_empty());
}

#[test]
fn programs_on_the_list_are_matched_by_file_name() {
    let list: Vec<String> = rules::DEFAULT_EXCLUDED.map(Into::into).to_vec();
    assert!(rules::excluded(&list, [r"C:\Program Files\KeePassXC\KeePassXC.exe"]));
    assert!(rules::excluded(&list, ["notepad.exe", "1Password.exe"]));
    assert!(!rules::excluded(&list, ["notepad.exe", ""]));
}

#[test]
fn likely_keys_are_recognised_and_prose_is_not() {
    let key = |p: &str, n: usize| format!("{p}{}", "a1".repeat(n));
    for secret in [
        key("ghp_", 18),
        key("sk-", 20),
        format!("AKIA{}", "ABCD1234ABCD1234"),
        format!("export TOKEN={}", key("glpat-", 10)),
        "-----BEGIN OPENSSH PRIVATE KEY-----\nabc".into(),
        "DB_PASSWORD=hunter2hunter".into(),
        "\"client_secret\": \"abc123def456\",".into(),
        "Authorization: Bearer abc.def".into(),
        format!("eyJ{}.{}.{}", "a".repeat(20), "b".repeat(20), "c".repeat(20)),
    ] {
        assert!(rules::likely_secret(&secret), "{secret}");
    }
    for plain in ["Mật khẩu ở trong thư", "Password: see the mail", "https://example.com/a?b=c", "sk-1", "the secret to good bread", "a task-id is short"] {
        assert!(!rules::likely_secret(plain), "{plain}");
    }
}

#[test]
fn only_one_web_address_is_a_link() {
    for url in ["https://example.com", " http://a.b/c?d=1#e \n", "HTTPS://[::1]:8080/x", "https://user@example.com/đường"] {
        assert!(rules::single_url(url).is_some(), "{url}");
    }
    for not in ["ftp://a", "https://", "https:///x", "see https://a.com", "https://a.com https://b.com", "file:///c", "javascript:alert(1)", "https://:80"] {
        assert!(rules::single_url(not).is_none(), "{not}");
    }
}

/// A bottom-up 24 bit picture, 2 by 2.
fn bitmap() -> Vec<u8> {
    let mut d = vec![0u8; 40];
    d[0] = 40;
    d[4] = 2;
    d[8] = 2;
    d[14] = 24;
    d.extend([1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0]);
    d
}

#[test]
fn pictures_are_checked_before_they_are_read() {
    let d = bitmap();
    assert_eq!(dib::dimensions(&d), Some((2, 2)));
    let t = dib::thumbnail(&d);
    assert_eq!((t.width, t.height), (2, 2));
    assert_eq!(t.pixels, [7, 8, 9, 255, 10, 11, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255], "top line first");
    assert_eq!(dib::dimensions(&d[..d.len() - 1]), None, "the header promises more than there is");
    let mut huge = d.clone();
    huge[4..8].copy_from_slice(&i32::MAX.to_le_bytes());
    assert_eq!(dib::dimensions(&huge), None);
    assert_eq!(dib::dimensions(&d[..20]), None);
}

#[test]
fn file_lists_and_old_pins_are_read_whole_or_not_at_all() {
    let block = dib::drop_block(&["C:\\a".into()]);
    assert_eq!(block.len(), 20 + 12);
    assert_eq!(&block[20..24], [b'C', 0, b':', 0]);
    let mut pins = Vec::new();
    for s in ["một", "two"] {
        pins.extend((s.len() as u32).to_le_bytes());
        pins.extend(s.as_bytes());
    }
    assert_eq!(dib::old_pins(&pins).unwrap(), ["một", "two"]);
    assert_eq!(dib::old_pins(&pins[..pins.len() - 1]), None);
    assert_eq!(dib::old_pins(&[255, 255, 255, 255, 0]), None);
}

#[test]
fn search_ignores_marks_and_filters_by_kind() {
    let dir = Dir::new("search");
    let mut s = dir.open(Limits::default(), 0);
    let a = s.add(&text("Đường dẫn TỚI tệp"), 1).unwrap();
    let b = s.add(&Clip::Files(vec![r"C:\Ảnh\Hóa đơn.pdf".into()]), 2).unwrap();
    let c = s.add(&image(1, 10), 3).unwrap();
    s.set_pinned(a, true, 3).unwrap();
    let find = |f, q: &str| popup::matching(s.entries(), f, q);
    assert_eq!(find(Filter::All, ""), [a, c, b], "pins first");
    assert_eq!(find(Filter::All, "duong toi"), [a]);
    assert_eq!(find(Filter::All, "đu\u{31b}o\u{31b}\u{300}ng"), [a], "decomposed input");
    assert_eq!(find(Filter::All, "hoa don"), [b]);
    assert_eq!(find(Filter::Images, "10x10"), [c]);
    assert_eq!(find(Filter::Files, "toi"), [] as [u64; 0]);
    assert_eq!(find(Filter::Pinned, ""), [a]);
    assert_eq!(find(Filter::Text, ""), [a]);
}

#[test]
fn the_selection_stays_in_view_and_500_rows_paint_only_what_shows() {
    let dir = Dir::new("rows");
    let mut s = dir.open(Limits::default(), 0);
    for i in 0..MAX_ENTRIES + 1 {
        s.add(&text(&format!("entry {i}")), i as u64).unwrap();
    }
    assert_eq!(s.entries().len(), MAX_ENTRIES);
    let shown = popup::matching(s.entries(), Filter::All, "");
    let mut m = Model::default();
    m.step(499, shown.len());
    assert_eq!((m.selected, m.top), (499, 492));
    m.step(-499, shown.len());
    assert_eq!((m.selected, m.top), (0, 0));
    m.scroll(3, shown.len());
    assert_eq!((m.selected, m.top), (3, 3));
    m.settle(2);
    assert_eq!((m.selected, m.top), (1, 0));
    m.settle(0);
    assert_eq!((m.selected, m.top), (0, 0));
    for lang in [crate::text::Lang::Vi, crate::text::Lang::En] {
        let view = popup::View { model: &m, entries: s.entries(), shown: &shown, lang, now: 600, paused: false, notice: "" };
        let items = popup::items(&view);
        assert_eq!(items.iter().filter(|i| matches!(i.kind, crate::ui::Kind::Clip { .. })).count(), popup::ROWS);
        for (i, a) in items.iter().enumerate() {
            let r = a.rect;
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= popup::WIDTH && r.y + r.h <= popup::HEIGHT);
            for o in items.iter().skip(i + 1).filter(|o| a.cmd.is_some() && o.cmd.is_some()) {
                let p = o.rect;
                assert!(r.x + r.w <= p.x || p.x + p.w <= r.x || r.y + r.h <= p.y || p.y + p.h <= r.y, "{} {}", a.text, o.text);
            }
        }
    }
}

#[test]
fn only_a_single_link_is_handed_to_a_downloader() {
    let text = |t: &str| Clip::Text(t.into());
    assert_eq!(super::handoff::link(&text(" https://example.test/a.zip\n")), Some("https://example.test/a.zip"));
    assert_eq!(super::handoff::link(&text("see https://example.test/a.zip")), None);
    assert_eq!(super::handoff::link(&text("file:///c:/a.zip")), None);
    assert_eq!(super::handoff::link(&Clip::Files(vec!["https://example.test/a.zip".into()])), None);
}

#[test]
fn the_download_question_names_only_the_host() {
    assert_eq!(super::handoff::host("https://user:pw@files.example.test:8443/a.zip?token=1"), "files.example.test");
    assert_eq!(super::handoff::host("http://[2001:db8::1]:80/x"), "2001:db8::1");
    assert_eq!(super::handoff::host("https://example.test?x@evil.test"), "example.test");
}
