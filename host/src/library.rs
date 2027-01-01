//! The library owns references only. Drafts and target choices are never serialized here.
use crate::{
    files::write,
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
    /// Adds several files at once. A duplicate or a bad file never stops the good ones.
    pub fn add_all(&mut self, paths: &[String]) -> Batch {
        let mut batch = Batch::default();
        for p in paths {
            if self.entries.iter().any(|x| key(x) == key(p)) {
                batch.duplicates += 1;
            } else if plausible(p) {
                self.entries.push(p.clone());
                batch.added += 1;
            } else {
                batch.failed += 1;
            }
        }
        batch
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
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Batch {
    pub added: usize,
    pub duplicates: usize,
    pub failed: usize,
}
impl Batch {
    pub fn message(&self, l: crate::text::Lang) -> String {
        format!(
            "{} {} · {} {} · {} {}",
            l.pick("Đã thêm", "Added"), self.added,
            l.pick("trùng", "duplicate"), self.duplicates,
            l.pick("lỗi", "failed"), self.failed
        )
    }
}
/// The answer of a multiple-selection file dialog: one full path, or a folder followed by
/// file names, each ended by a zero and the list by one more.
pub fn selection(buffer: &[u16]) -> Vec<String> {
    let parts: Vec<String> = buffer
        .split(|c| *c == 0)
        .take_while(|p| !p.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.split_first() {
        Some((folder, names)) if !names.is_empty() => names
            .iter()
            .map(|n| format!("{}\\{n}", folder.trim_end_matches('\\')))
            .collect(),
        _ => parts,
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
    Search,
    Clear,
    Type(char),
    /// Open the type list or the tile size list; `Filter` and `Density` are the choice.
    Filters,
    Densities,
    Filter(usize),
    Density(usize),
    Scroll(i32),
    Seek(usize),
    Browse(i32),
    Back,
}
#[derive(Default, Clone)]
pub struct Shelf {
    pub draft: Option<String>,
    pub selected: Option<usize>,
    pub page: usize,
    pub grid: Grid,
    pub replacing: bool,
    pub hits: Option<Vec<usize>>,
    pub notice: String,
}
#[derive(Default, Clone)]
pub struct Grid {
    pub row: usize,
    pub density: usize,
    pub filter: usize,
    pub query: String,
    pub editing: bool,
    pub last: usize,
    pub position: usize,
}
impl Grid {
    pub fn columns(&self) -> usize {
        [4, 5, 3][self.density]
    }
    pub fn rows(&self) -> usize {
        self.columns()
    }
    /// Entries that pass the type and file name filters, in library order.
    pub fn matches(&self, entries: &[String]) -> Vec<usize> {
        let q = crate::search::fold(&self.query);
        let kind = |p: &str| match media(p) {
            Some(Background::Live(_)) => 2,
            _ => 1,
        };
        entries
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                (self.filter == 0 || self.filter == kind(p))
                    && (q.is_empty()
                        || crate::search::fold(p.rsplit(['/', '\\']).next().unwrap_or(p))
                            .contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }
    /// The visible part of `count` matches; also keeps the scroll row inside the list.
    pub fn range(&mut self, count: usize) -> std::ops::Range<usize> {
        self.last = count.div_ceil(self.columns()).saturating_sub(self.rows());
        self.row = self.row.min(self.last);
        let first = self.row * self.columns();
        first..count.min(first + self.rows() * self.columns())
    }
    /// Moves from visible card `at` by `delta` matches and scrolls only as far as needed.
    /// Returns the new visible card.
    pub fn step(&mut self, at: usize, delta: isize, count: usize) -> usize {
        let cols = self.columns();
        let from = self.row * cols + at;
        let last = count.saturating_sub(1);
        let to = match from.checked_add_signed(delta) {
            Some(to) if to <= last => to,
            // down into a short last row lands on its last card
            Some(_) if from / cols < last / cols => last,
            Some(_) => from,
            // up from the top row stays in its column
            None => from % cols,
        };
        let row = to / cols;
        self.row = self.row.min(row).max((row + 1).saturating_sub(self.rows()));
        to - self.row * cols
    }
    pub fn change(&mut self, a: Action) {
        use Action::*;
        self.editing = matches!(a, Search | Type(_));
        match a {
            Clear => self.query.clear(),
            Type('\u{8}') => {
                self.query.pop();
            }
            // a leading space is the key that opened the box
            Type(c)
                if !c.is_control()
                    && !(c == ' ' && self.query.is_empty())
                    && self.query.chars().count() < 64 =>
            {
                self.query.push(c)
            }
            Filter(kind) if kind != self.filter => self.filter = kind % 3,
            Density(density) => {
                let first = self.row * self.columns();
                self.density = density % 3;
                self.row = first / self.columns();
                return;
            }
            Scroll(d) => {
                self.row = self.row.saturating_add_signed(d as isize);
                return;
            }
            Seek(row) => {
                self.row = row;
                return;
            }
            _ => return,
        }
        self.row = 0;
    }
}
impl Shelf {
    pub fn change(&mut self, action: Action) {
        if matches!(action, Action::Filter(_) | Action::Clear | Action::Type(_)) {
            self.hits = None;
        }
        self.grid.change(action);
    }
    /// The next or previous match in the large view; the grid stays where it was.
    pub fn browse(&mut self, m: &Manifest, delta: i32) {
        let hits = self
            .hits
            .get_or_insert_with(|| self.grid.matches(&m.entries));
        if let Some(at) = hits.iter().position(|i| Some(*i) == self.selected) {
            let next = (at as i64 + delta as i64).rem_euclid(hits.len() as i64);
            self.selected = Some(hits[next as usize]);
        }
    }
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
    pub grid: Grid,
    /// Entries that match the filters; on the wallpaper page, all entries.
    pub count: usize,
    pub total: usize,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bulk_add_counts_skips_and_persists() {
        let dir = std::env::temp_dir().join(format!("wa-media-bulk-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            fs::write(&p, bytes).unwrap();
            p.to_str().unwrap().to_string()
        };
        let png: &[u8] = b"\x89PNG\r\n\x1a\n12345678";
        let (a, b) = (file("a.png", png), file("b.png", png));
        let video = file("c.mp4", b"\0\0\0\x18ftypmp42\0\0\0\0");
        assert!(plausible(&video), "video fixture");
        let bad = file("bad.png", b"not an image at all");
        let f = dir.join("library.json");
        let mut m = Manifest::load(&f, &Settings::default()).unwrap();
        m.insert(&a, None);
        let before = m.entries.len();
        let missing = dir.join("gone.png").to_str().unwrap().to_string();
        let chosen = [a.clone(), bad, b.clone(), missing, video.clone(), b.to_uppercase()];
        let batch = m.add_all(&chosen);
        assert_eq!(batch, Batch { added: 2, duplicates: 2, failed: 2 });
        assert_eq!(&m.entries[before..], [b, video]);
        write(&f, &m).unwrap();
        assert_eq!(Manifest::load(&f, &Settings::default()).unwrap(), m);
        // A cancelled dialog gives no files and changes nothing.
        let same = m.clone();
        assert_eq!(m.add_all(&selection(&[0, 0])), Batch::default());
        assert_eq!(m, same);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn multiple_selection_buffer() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(selection(&wide("C:\\ảnh\\one.png\0\0junk")), ["C:\\ảnh\\one.png"]);
        assert_eq!(
            selection(&wide("D:\\\0a.png\0b.mp4\0\0")),
            ["D:\\a.png", "D:\\b.mp4"]
        );
    }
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
        let s = Settings {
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

#[test]
fn browse_filtered_library_keeps_origin_and_wraps() {
    use Action::*;
    let name = |i| format!("{i}.{}", if i % 2 == 0 { "jpg" } else { "mp4" });
    let m = Manifest {
        version: 1,
        entries: (0..199).map(name).collect(),
    };
    let mut shelf = Shelf {
        selected: Some(198),
        ..Default::default()
    };
    shelf.change(Filter(1));
    shelf.change(Seek(21));
    shelf.browse(&m, 1);
    assert_eq!(shelf.selected, Some(0));
    shelf.browse(&m, -1);
    assert_eq!(shelf.selected, Some(198));
    assert_eq!(shelf.grid.row, 21);
    shelf.change(Type('x'));
    shelf.browse(&m, -1);
    assert!(shelf.hits.as_ref().unwrap().is_empty());
    shelf.change(Clear);
    shelf.browse(&m, -1);
    assert_eq!(shelf.selected, Some(196));
}

#[test]
fn arrow_keys_move_over_199_cards_and_scroll_as_needed() {
    let mut g = Grid::default();
    // 4 x 4 cards are visible; 199 entries give 50 rows, the last with 3 cards
    assert_eq!(g.range(199), 0..16);
    assert_eq!(g.step(0, -1, 199), 0);
    assert_eq!(g.step(2, -4, 199), 2);
    assert_eq!((g.step(15, 1, 199), g.row), (12, 1));
    assert_eq!((g.step(0, -4, 199), g.row), (0, 0));
    // down from the row above the short last row goes to the last card
    g.row = usize::MAX;
    assert_eq!(g.range(199), 184..199);
    let at = g.step(11, 4, 199);
    assert_eq!((g.row * 4 + at, g.row), (198, 46));
    assert_eq!(g.step(at, 1, 199), at);
    assert_eq!(g.step(at, 4, 199), at);
    // page up, then End and Home
    assert_eq!((g.step(at, -16, 199), g.row), (2, 45));
    let at = g.step(2, 198 - (45 * 4 + 2), 199);
    assert_eq!(g.row * 4 + at, 198);
    assert_eq!((g.step(at, -198, 199), g.row), (0, 0));
    // one card only
    g.row = 0;
    assert_eq!(g.step(0, 1, 1), 0);
    assert_eq!(g.step(0, 4, 1), 0);
}

#[test]
fn search_box_ignores_a_leading_space_and_a_repeated_filter_keeps_the_row() {
    let mut g = Grid::default();
    g.change(Action::Type(' '));
    assert!(g.query.is_empty() && g.editing);
    g.row = 7;
    g.change(Action::Filter(0));
    assert_eq!(g.row, 7);
}
