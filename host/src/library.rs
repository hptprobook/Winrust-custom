//! The library owns references only. Drafts and target choices are never serialized here.
use crate::{
    profiles::write,
    settings::{Background, Settings},
    ui::Target,
};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Manifest {
    version: u32,
    pub entries: Vec<String>,
}
pub fn key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}
pub fn media(path: &str) -> Option<Background> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" | "png" | "bmp" => Some(Background::Image(path.into())),
        "mp4" | "webm" | "mkv" | "mov" | "avi" | "gif" => Some(Background::Live(path.into())),
        _ => None,
    }
}
pub fn path(b: &Background) -> &str {
    match b {
        Background::Image(p) | Background::Live(p) => p,
        _ => "",
    }
}
pub fn available(p: &str) -> bool {
    media(p).is_some() && fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0)
}
/// Reject wrong extensions and damaged headers before handing media to a decoder.
pub fn plausible(p: &str) -> bool {
    use std::io::Read;
    let mut buf = [0u8; 16];
    if !available(p)
        || fs::File::open(p)
            .and_then(|mut f| f.read_exact(&mut buf))
            .is_err()
    {
        return false;
    }
    match p
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => buf.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => buf.starts_with(&[255, 216, 255]),
        "bmp" => buf.starts_with(b"BM"),
        "gif" => buf.starts_with(b"GIF87a") || buf.starts_with(b"GIF89a"),
        "mkv" | "webm" => buf.starts_with(&[26, 69, 223, 163]),
        "avi" => buf.starts_with(b"RIFF") && &buf[8..12] == b"AVI ",
        "mp4" | "mov" => matches!(&buf[4..8], b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free"),
        _ => false,
    }
}
impl Manifest {
    pub fn load(file: &Path, s: &Settings) -> io::Result<Self> {
        match fs::read(file) {
            Ok(bytes) => {
                let m: Self = serde_json::from_slice(&bytes)?;
                if m.version != 1 || m.entries.iter().any(|p| media(p).is_none()) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Ok(m)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut m = Self {
                    version: 1,
                    entries: vec![],
                };
                for b in [&s.windows_background, &s.winapril_background] {
                    let p = path(b);
                    if plausible(p) {
                        m.insert(p, None);
                    }
                }
                write(file, &m)?;
                Ok(m)
            }
            Err(e) => Err(e),
        }
    }
    pub fn insert(&mut self, p: &str, replace: Option<usize>) -> usize {
        if let Some(i) = self.entries.iter().position(|x| key(x) == key(p)) {
            return i;
        }
        if let Some(i) = replace.filter(|i| *i < self.entries.len()) {
            self.entries[i] = p.into();
            return i;
        }
        self.entries.push(p.into());
        self.entries.len() - 1
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Add,
    Select(usize),
    Save,
    Cancel,
    Apply(Target),
    Remove,
    Locate,
    Next,
    Previous,
}
#[derive(Default, Clone)]
pub struct Shelf {
    pub draft: Option<String>,
    pub selected: Option<usize>,
    pub page: usize,
    pub replacing: bool,
    pub notice: String,
}
impl Shelf {
    pub fn cancel(&mut self) {
        self.draft = None;
        self.replacing = false;
    }
    pub fn preview<'a>(&'a self, m: &'a Manifest) -> Option<&'a str> {
        self.draft
            .as_deref()
            .or_else(|| m.entries.get(self.selected?).map(String::as_str))
    }
}
#[derive(Default, Clone)]
pub struct View {
    pub cards: Vec<(usize, String, bool, bool)>,
    pub preview: Background,
    pub selected: Option<usize>,
    pub missing: bool,
    pub draft: bool,
    pub notice: String,
    pub page: usize,
    pub count: usize,
}
pub fn apply(s: &mut Settings, target: Target, b: Background) {
    match target {
        Target::Windows => s.windows_background = b,
        Target::WinApril => s.winapril_background = b,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn library_lifecycle() {
        let dir = std::env::temp_dir().join(format!("wa-media-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let f = dir.join("library.json");
        let a = dir.join("ảnh.png");
        let p = a.to_str().unwrap();
        fs::write(&a, b"damaged image content").unwrap();
        assert!(!plausible(p));
        fs::write(&a, b"\x89PNG\r\n\x1a\n12345678").unwrap();
        let mut s = Settings {
            windows_background: Background::Image(p.into()),
            ..Default::default()
        };
        let mut m = Manifest::load(&f, &s).unwrap();
        assert_eq!(m.entries.len(), 1);
        assert_eq!(m.insert(&p.to_uppercase(), None), 0);
        assert_eq!(m.insert("D:/other/ảnh.png", None), 1);
        let mut shelf = Shelf {
            draft: Some("new.mp4".into()),
            selected: Some(0),
            ..Default::default()
        };
        shelf.cancel();
        assert_eq!(shelf.preview(&m), Some(p));
        apply(&mut s, Target::WinApril, media("new.mp4").unwrap());
        assert_eq!(path(&s.windows_background), p);
        m.entries.remove(0);
        write(&f, &m).unwrap();
        assert!(a.exists());
        assert_eq!(Manifest::load(&f, &s).unwrap(), m);
        fs::remove_file(a.clone()).unwrap();
        assert!(!available(p));
        fs::write(&a, []).unwrap();
        assert!(!available(p));
        assert!(media("project.json").is_none());
        fs::write(&f, b"broken").unwrap();
        assert!(Manifest::load(&f, &s).is_err());
        assert_eq!(fs::read(&f).unwrap(), b"broken");
        fs::remove_file(a).unwrap();
        fs::remove_file(f).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
