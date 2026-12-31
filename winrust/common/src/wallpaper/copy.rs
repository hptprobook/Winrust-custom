//! The BMP copy of the wallpaper the desktop paints. A picture that cannot be decoded never replaces a good copy.
use std::{io::Write, path::{Path, PathBuf}};

use super::{modified, needs_convert, replace_file};

/// Makes `dst` from the first of `sources` that `make` can turn into a BMP. When none works, the last good copy stays.
/// None: nothing to show, so the desktop paints the system colour.
pub(super) fn refresh(changed: bool, sources: &[PathBuf], dst: &Path, make: impl Fn(&Path, &Path) -> bool, log: impl Fn(&str)) -> Option<PathBuf> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let record = dst.with_extension("src");
    let recorded = std::fs::read_to_string(&record).ok();
    for src in sources {
        // the system wallpaper may be this very copy (rs-shell sets it)
        if src.to_string_lossy().eq_ignore_ascii_case(&dst.to_string_lossy()) { return dst.is_file().then(|| dst.to_owned()); }
        if !needs_convert(changed, dst.is_file(), modified(dst), modified(src), recorded.as_deref(), src) { return Some(dst.to_owned()); }
        std::fs::create_dir_all(dst.parent()?).ok()?;
        let tmp = dst.with_file_name(format!("wallpaper.{}.{}.tmp", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        if make(src, &tmp) && replace_file(&tmp, dst) {
            let _ = std::fs::write(&record, src.to_string_lossy().as_bytes());
            return Some(dst.to_owned());
        }
        let _ = std::fs::remove_file(&tmp);
        log(&format!("cannot use the wallpaper {}", src.display()));
    }
    let last = dst.is_file().then(|| dst.to_owned());
    log(if last.is_some() { "keeping the last good picture" } else { "no usable picture: showing the system colour" });
    last
}

/// Appends a line to wallpaper.log beside the copy; the file starts over when it grows large.
pub(super) fn log_beside(dst: &Path, line: &str) {
    let Some(dir) = dst.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let file = dir.join("wallpaper.log");
    let large = std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 * 1024);
    let opened = std::fs::OpenOptions::new().create(true).append(!large).write(true).truncate(large).open(file);
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = opened { let _ = writeln!(f, "{time} {line}"); }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("winrust-wallpaper-copy-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir(&d).unwrap();
            Self(d)
        }
        fn file(&self, name: &str, text: &str) -> PathBuf {
            let p = self.0.join(name);
            std::fs::write(&p, text).unwrap();
            p
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    /// A stand-in decoder: a source that says "bad" cannot be read.
    fn make(src: &Path, dst: &Path) -> bool {
        let text = std::fs::read_to_string(src).unwrap_or_default();
        !text.is_empty() && text != "bad" && std::fs::write(dst, text).is_ok()
    }

    fn read(p: Option<PathBuf>) -> String { std::fs::read_to_string(p.unwrap()).unwrap() }

    #[test]
    fn a_missing_copy_is_made_and_a_stale_one_replaced() {
        let d = Dir::new("stale");
        let dst = d.0.join("wallpaper.bmp");
        let a = d.file("a.jpg", "a");
        assert_eq!(read(refresh(false, std::slice::from_ref(&a), &dst, make, |_| {})), "a");
        std::fs::write(&dst, "old").unwrap();
        assert_eq!(read(refresh(true, &[a], &dst, make, |_| {})), "a");
        let b = d.file("b.jpg", "b");
        assert_eq!(read(refresh(false, &[b], &dst, make, |_| {})), "b");
    }

    #[test]
    fn a_broken_picture_falls_back_to_the_next_then_the_last_good_one() {
        let d = Dir::new("broken");
        let dst = d.0.join("wallpaper.bmp");
        let (bad, cached) = (d.file("bad.heic", "bad"), d.file("TranscodedWallpaper", "cached"));
        let lines = std::cell::Cell::new(0);
        let count = |_: &str| lines.set(lines.get() + 1);
        assert_eq!(read(refresh(true, &[bad.clone(), cached], &dst, make, count)), "cached");
        assert_eq!(lines.get(), 1);
        assert_eq!(read(refresh(true, std::slice::from_ref(&bad), &dst, make, count)), "cached");
        assert_eq!(read(refresh(true, &[], &dst, make, count)), "cached");
        std::fs::remove_file(&dst).unwrap();
        assert_eq!(refresh(true, &[bad], &dst, make, count), None);
        assert_eq!(std::fs::read_dir(&d.0).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "tmp")).count(), 0);
    }

    /// First start: %LOCALAPPDATA%\\rs-shell does not exist yet. The real decoder turns the chosen PNG into the BMP there.
    #[test]
    fn a_missing_folder_is_made_before_the_png_is_copied() {
        let d = Dir::new("noparent");
        let png = d.0.join("current.png");
        std::fs::write(&png, b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90\x77\x53\xde\x00\x00\x00\x0c\x49\x44\x41\x54\x78\x9c\x63\x50\x70\x68\x00\x00\x01\x64\x00\xe1\xc7\x13\xc9\xf6\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82").unwrap();
        // forced (first_wallpaper) and not forced: a missing copy is made either way
        for (changed, shell) in [(true, "forced"), (false, "unforced")] {
            let dst = d.0.join(shell).join("rs-shell").join("wallpaper.bmp");
            assert!(!dst.parent().unwrap().exists());
            let shown = refresh(changed, std::slice::from_ref(&png), &dst, super::super::decode, |_| {});
            assert_eq!(shown.as_deref(), Some(dst.as_path()));
            assert!(std::fs::read(&dst).unwrap().starts_with(b"BM"));
            assert_eq!(std::fs::read_to_string(dst.with_extension("src")).unwrap(), png.to_string_lossy());
        }
    }
}
