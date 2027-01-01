use super::{panel, sys};
use std::{cell::RefCell, collections::HashMap, sync::mpsc};
use winapril::{
    files::{file, write},
    library::*,
    settings::Settings,
};
use windows::Win32::{Foundation::SIZE, System::Com::*, UI::Shell::*};
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
const STORE: &str = "wallpapers-v1.json";
struct Bitmap(isize);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                DeleteObject(self.0 as _);
            }
        }
    }
}
struct Cache {
    tx: mpsc::SyncSender<String>,
    rx: mpsc::Receiver<(String, Bitmap, bool)>,
    missing: std::collections::HashSet<String>,
    images: HashMap<String, Option<Bitmap>>,
}
impl Cache {
    fn new() -> Self {
        let (tx, requests) = mpsc::sync_channel::<String>(12);
        let (results, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            for path in requests {
                let missing = !available(&path);
                let bitmap = if missing {
                    Bitmap(0)
                } else {
                    thumbnail(&path).unwrap_or(Bitmap(0))
                };
                if results.send((path, bitmap, missing)).is_err() {
                    break;
                }
            }
            CoUninitialize();
        });
        Self {
            tx,
            rx,
            missing: Default::default(),
            images: HashMap::new(),
        }
    }
}
fn thumbnail(path: &str) -> Option<Bitmap> {
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(windows::core::PCWSTR(sys::wide(path).as_ptr()), None)
                .ok()?;
        let h = item
            .GetImage(SIZE { cx: 240, cy: 150 }, SIIGBF_THUMBNAILONLY)
            .ok()?;
        Some(Bitmap(h.0 as isize))
    }
}
thread_local! {
static DATA:RefCell<Option<(Manifest,Shelf)>>=const{RefCell::new(None)};
static CACHE:RefCell<Option<Cache>>=const{RefCell::new(None)};
}
pub fn init(s: &Settings) {
    DATA.set(
        Manifest::load(&file(STORE), s)
            .ok()
            .map(|m| (m, Shelf::default())),
    )
}
pub fn leave() {
    super::paint::clear_previews();
    CACHE.set(None);
    DATA.with_borrow_mut(|d| {
        if let Some((_, s)) = d {
            s.cancel()
        }
    })
}
pub fn bitmap(path: &str) -> isize {
    CACHE.with_borrow(|c| {
        c.as_ref()
            .and_then(|c| c.images.get(path)?.as_ref())
            .map_or(0, |b| b.0)
    })
}
pub fn change(a: Action) {
    DATA.with_borrow_mut(|data| {
        if let Some((_, s)) = data {
            s.change(a);
            s.notice.clear();
        }
    });
}
/// Moves the keyboard focus from visible card `at`; returns the card that has it now.
pub fn step(at: usize, delta: isize) -> usize {
    DATA.with_borrow_mut(|data| {
        let Some((m, s)) = data else { return at };
        let hits = s.hits.get_or_insert_with(|| s.grid.matches(&m.entries));
        s.grid.editing = false;
        s.grid.step(at, delta, hits.len())
    })
}
/// Leaving the library page closes the large view and the search box.
pub fn close() {
    DATA.with_borrow_mut(|data| {
        if let Some((_, s)) = data {
            s.cancel();
            s.selected = None;
            s.grid.editing = false;
        }
    });
    // files may have come back or gone meanwhile: check them again
    CACHE.set(None);
}
pub fn view(settings: &Settings, full: bool) -> View {
    DATA.with_borrow_mut(|data| {
        let Some((m, s)) = data else {
            return View {
                notice: settings
                    .language
                    .pick("Không đọc được thư viện", "Cannot read library")
                    .into(),
                ..Default::default()
            };
        };
        let mut v = View {
            page: s.page,
            count: m.entries.len(),
            total: m.entries.len(),
            selected: s.selected,
            draft: s.draft.is_some(),
            notice: s.notice.clone(),
            ..Default::default()
        };
        let indices = if full {
            let hits = s.hits.get_or_insert_with(|| s.grid.matches(&m.entries));
            v.count = hits.len();
            let range = s.grid.range(hits.len());
            v.grid = s.grid.clone();
            let visible = hits[range].to_vec();
            if let Some(p) = s.preview(m) {
                v.missing = !available(p);
                v.preview = media(p).unwrap_or_default();
                v.grid.position = s
                    .hits
                    .as_ref()
                    .and_then(|h| h.iter().position(|i| Some(*i) == s.selected))
                    .unwrap_or(0);
            }
            visible
        } else {
            let start = s.page * 6;
            (start..(start + 6).min(m.entries.len())).collect()
        };
        CACHE.with_borrow_mut(|slot| {
            let c = slot.get_or_insert_with(Cache::new);
            while let Ok((path, bmp, missing)) = c.rx.try_recv() {
                if let Some(b) = c.images.get_mut(&path) {
                    *b = Some(bmp);
                    if missing {
                        c.missing.insert(path);
                    }
                }
            }
            let visible = |p: &String| indices.iter().any(|&i| m.entries[i] == *p);
            c.images.retain(|p, b| b.is_none() || visible(p));
            c.missing.retain(visible);
            for i in indices {
                let p = &m.entries[i];
                if !c.images.contains_key(p) && c.tx.try_send(p.clone()).is_ok() {
                    c.images.insert(p.clone(), None);
                }
                v.cards
                    .push((i, p.clone(), c.missing.contains(p), bitmap_ready(c, p)));
            }
        });
        v
    })
}
fn bitmap_ready(c: &Cache, p: &str) -> bool {
    c.images
        .get(p)
        .and_then(Option::as_ref)
        .is_some_and(|b| b.0 != 0)
}
/// The media of a library card, for dropping it onto a display.
pub fn media_at(index: usize) -> Option<winapril::settings::Background> {
    DATA.with_borrow(|d| {
        d.as_ref()?
            .0
            .entries
            .get(index)
            .filter(|p| plausible(p))
            .and_then(|p| media(p))
    })
}
thread_local! {static POSTERS:RefCell<HashMap<String,Bitmap>>=RefCell::new(HashMap::new());}
/// A video's still picture as the shell knows it, read once; 0 when it has none.
pub fn poster(path: &str) -> isize {
    POSTERS.with_borrow_mut(|p| {
        if p.len() > 16 {
            p.clear();
        }
        p.entry(path.to_string())
            .or_insert_with(|| thumbnail(path).unwrap_or(Bitmap(0)))
            .0
    })
}
fn note(text: &str) {
    DATA.with_borrow_mut(|data| {
        if let Some((_, s)) = data {
            s.notice = text.into()
        }
    });
    super::refresh()
}

/// Saves a whole selection in one write. No background changes.
fn add_all(files: &[String], l: winapril::text::Lang) {
    DATA.with_borrow_mut(|data| {
        let Some((m, s)) = data else { return };
        s.cancel();
        let mut next = m.clone();
        let batch = next.add_all(files);
        if batch.added > 0 && write(&file(STORE), &next).is_err() {
            s.notice = l
                .pick("Không lưu được thư viện", "Cannot save library")
                .into();
            return;
        }
        if batch.added > 0 {
            s.page = m.entries.len() / 6;
            s.grid = Grid {
                row: m.entries.len() / s.grid.columns(),
                density: s.grid.density,
                ..Default::default()
            };
            s.selected = None;
        }
        s.hits = None;
        *m = next;
        s.notice = batch.message(l);
    });
    super::refresh()
}

pub fn action(a: Action, settings: &Settings) {
    use Action::*;
    let l = settings.language;
    if a == Remove {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let prompt = sys::wide(l.pick(
            "Gỡ khỏi thư viện? Tệp gốc và hình nền đang dùng sẽ được giữ lại.",
            "Remove from library? The original file and active wallpapers will be kept.",
        ));
        if unsafe {
            MessageBoxW(
                panel::owner(),
                prompt.as_ptr(),
                sys::wide("WinApril").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            )
        } != IDYES
        {
            return;
        }
    }
    let mut picked = None;
    const MEDIA: &str = "Media|*.jpg;*.jpeg;*.png;*.bmp;*.mp4;*.webm;*.mkv;*.mov;*.avi;*.gif";
    if matches!(a, Add | Locate) {
        let title = l.pick("Chọn ảnh hoặc video", "Select pictures or videos");
        let files = if a == Add {
            match sys::pick_files(panel::owner(), title, MEDIA) {
                Ok(files) => files,
                Err(()) => {
                    return note(l.pick(
                        "Chọn quá nhiều tệp, hãy chia nhỏ",
                        "Too many files, add them in parts",
                    ));
                }
            }
        } else {
            sys::pick_file(panel::owner(), title, MEDIA)
                .into_iter()
                .collect()
        };
        if files.len() > 1 {
            return add_all(&files, l);
        }
        let Some(p) = files.into_iter().next() else {
            return;
        };
        if !plausible(&p) {
            note(l.pick("Tệp hỏng hoặc không hỗ trợ", "Invalid or unsupported file"));
            return;
        }
        picked = Some(p);
    }
    let mut target = None;
    DATA.with_borrow_mut(|data| {
        let Some((m, s)) = data else { return };
        s.notice.clear();
        s.grid.editing = false;
        match a {
            Search | Clear | Type(_) | Filter(_) | Density(_) | Scroll(_) | Seek(_) => {
                s.change(a)
            }
            // the lists are menus of the window: their choice comes back as Filter or Density
            Filters | Densities => {}
            Back => {
                s.cancel();
                s.selected = None;
            }
            Browse(delta) => s.browse(m, delta),
            Add | Locate => {
                s.draft = picked;
                s.replacing = a == Locate
            }
            Cancel => s.cancel(),
            Select(i) => {
                s.cancel();
                s.selected = Some(i)
            }
            Previous | Next => {
                s.cancel();
                s.page = if a == Previous {
                    s.page.saturating_sub(1)
                } else {
                    (s.page + 1).min(m.entries.len().saturating_sub(1) / 6)
                };
                s.selected = None
            }
            Save | Remove => {
                let mut next = m.clone();
                let selection = if a == Save {
                    let Some(p) = s.draft.as_deref().filter(|p| plausible(p)) else {
                        s.notice = l.pick("Tệp không hợp lệ", "Invalid file").into();
                        return;
                    };
                    Some(next.insert(p, if s.replacing { s.selected } else { None }))
                } else {
                    let Some(i) = s.selected.filter(|i| *i < next.entries.len()) else {
                        return;
                    };
                    next.entries.remove(i);
                    None
                };
                if write(&file(STORE), &next).is_err() {
                    s.notice = l
                        .pick("Không lưu được thư viện", "Cannot save library")
                        .into();
                    return;
                }
                s.hits = None;
                *m = next;
                s.cancel();
                s.selected = selection;
                CACHE.set(None);
                if let Some(i) = selection {
                    s.grid = Grid {
                        row: i / s.grid.columns(),
                        density: s.grid.density,
                        ..Default::default()
                    };
                }
                s.page =
                    selection.map_or(s.page.min(m.entries.len().saturating_sub(1) / 6), |i| i / 6);
                s.notice = if a == Save {
                    l.pick("Đã lưu vào thư viện", "Saved to library")
                } else {
                    l.pick("Đã gỡ, giữ tệp gốc", "Removed, original kept")
                }
                .into();
            }
            Apply(t) => {
                if s.draft.is_none() {
                    if let Some(b) = s.preview(m).filter(|p| plausible(p)).and_then(media) {
                        target = Some((t, b));
                        s.notice = l.pick("Đã chọn hình nền", "Background selected").into();
                    } else {
                        s.notice = l
                            .pick("Tệp hỏng hoặc không có sẵn", "Invalid or unavailable file")
                            .into();
                    }
                }
            }
        }
    });
    if let Some((t, b)) = target {
        super::set_background(t, b)
    } else {
        super::refresh()
    }
}

pub fn pending() -> bool {
    CACHE.with_borrow(|c| {
        c.as_ref()
            .is_some_and(|c| c.images.values().any(Option::is_none))
    })
}
