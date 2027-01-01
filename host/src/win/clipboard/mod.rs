//! The clipboard history of the host: the store, the listener that runs only while history is on and
//! not paused, and the popup. It does not depend on the WinRust taskbar.

mod actions;
mod listen;
mod paste;
pub mod popup;
mod system;

use std::{
    path::PathBuf,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::*,
};
use winapril::{
    clipboard::{Clip, Error, Kind, Limits, Store, dib, handoff::{self, Downloader}, rules},
    settings::Settings,
    text::Lang,
};

/// Posted to the host when the history changed.
pub const CHANGED: u32 = WM_APP + 45;

pub(super) use listen::copied_text;
const EXPIRE_EVERY: Duration = Duration::from_secs(3600);

#[derive(Clone)]
struct Config {
    skip_secrets: bool,
    excluded: Vec<String>,
    lang: Lang,
}

struct Service {
    store: Option<Store<system::Dpapi>>,
    listener: Option<listen::Listener>,
    config: Config,
    problem: Option<String>,
    /// Told once.
    told: Option<String>,
    expired: Option<Instant>,
}

static SERVICE: Mutex<Service> = Mutex::new(Service { store: None, listener: None, config: Config { skip_secrets: true, excluded: Vec::new(), lang: Lang::Vi }, problem: None, told: None, expired: None });
/// Which listener may still add: a read that ends after pause or off is dropped.
static CURRENT: AtomicU64 = AtomicU64::new(0);

fn service() -> MutexGuard<'static, Service> {
    SERVICE.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

fn local(path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(path))
}

/// The downloader and the link of entry `id`, when both exist.
fn offer(id: u64, lang: Lang) -> Option<(Box<dyn Downloader>, String)> {
    let downloader = downloader(lang)?;
    let clip = service().store.as_mut()?.load(id).ok()?;
    Some((downloader, handoff::link(&clip)?.to_string()))
}

fn describe(e: Error, lang: Lang) -> &'static str {
    match e {
        Error::Rejected => lang.pick("Mục này quá lớn hoặc trống.", "This item is too large or empty."),
        Error::Full => lang.pick("Các mục ghim đã chiếm hết chỗ.", "Pins leave no room."),
        Error::PinLimit => lang.pick("Đã đạt giới hạn mục ghim (100 mục, 50 MB).", "Pin limit reached (100 entries, 50 MB)."),
        Error::Missing => lang.pick("Mục này không còn hoặc đã hỏng.", "This item is gone or damaged."),
        Error::Seal => lang.pick("Windows không mã hoá được: không lưu gì.", "Windows cannot encrypt: nothing is kept."),
        Error::Disk => lang.pick("Không đọc ghi được thư mục lịch sử bộ nhớ tạm.", "The clipboard history folder cannot be read or written."),
    }
}

/// Pinned texts of WinRust's own history. Its file is read and left as it is.
/// True when there is nothing more to import.
fn import_old_pins(store: &mut Store<system::Dpapi>) -> bool {
    use winapril::clipboard::Seal;
    let Some(file) = local(r"WinRust\clipboard-pins.bin") else { return true };
    let sealed = match std::fs::read(file) {
        Ok(sealed) => sealed,
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    let Some(pins) = system::Dpapi.open(&sealed).and_then(|plain| dib::old_pins(&plain)) else { return false };
    // the last added is on top: the first pin goes in last
    pins.into_iter().rev().all(|text| match store.add(&Clip::Text(text), now()) {
        Ok(id) => store.set_pinned(id, true, now()).is_ok(),
        Err(e) => e == Error::Rejected,
    })
}

/// Follows the settings. True when the old pins have just been imported.
pub fn apply(s: &Settings, host: HWND) -> bool {
    let mut imported = false;
    let stopped = {
        let mut service = service();
        service.config = Config { skip_secrets: s.clipboard_skip_secrets, excluded: s.clipboard_excluded.clone(), lang: s.language };
        let dir = local(r"WinApril\Clipboard");
        if service.store.is_none()
            && let Some(dir) = dir.filter(|d| s.clipboard || d.exists())
        {
            match Store::open(&dir, system::Dpapi, Limits::default(), now()) {
                Ok(store) => {
                    service.problem = store.set_aside.then(|| s.language.pick("Không đọc được lịch sử cũ: đã giữ riêng, chưa xoá.", "Old history could not be read: it was set aside, not deleted.").into());
                    service.store = Some(store);
                }
                Err(e) => service.problem = Some(describe(e, s.language).into()),
            }
        }
        if s.clipboard
            && !s.clipboard_imported
            && let Some(store) = service.store.as_mut()
        {
            imported = import_old_pins(store);
        }
        if s.clipboard && !s.clipboard_paused && service.store.is_some() {
            if service.listener.is_none() {
                let generation = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
                service.listener = listen::Listener::start(generation, host as isize);
                if service.listener.is_none() {
                    service.problem = Some(s.language.pick("Không theo dõi được bộ nhớ tạm.", "The clipboard cannot be watched.").into());
                }
            }
            None
        } else {
            CURRENT.fetch_add(1, Ordering::SeqCst);
            service.listener.take()
        }
    };
    // joined outside the lock: the thread may be waiting for it
    drop(stopped);
    popup::restyle(s);
    imported
}

/// A problem the user has not been told yet.
pub fn news() -> Option<String> {
    let mut service = service();
    if service.problem == service.told {
        return None;
    }
    service.told = service.problem.clone();
    service.problem.clone()
}

pub fn problem() -> Option<String> {
    service().problem.clone()
}

/// Called on the host's timer: removes what is past its age, once an hour.
pub fn tick() {
    let mut service = service();
    if service.expired.is_none_or(|t| t.elapsed() >= EXPIRE_EVERY) {
        service.expired = Some(Instant::now());
        if let Some(store) = service.store.as_mut() {
            let _ = store.expire(now());
        }
    }
}

pub fn clear(all: bool) {
    let mut service = service();
    let lang = service.config.lang;
    if let Some(store) = service.store.as_mut() {
        service.problem = store.clear(all).err().map(|e| describe(e, lang).into());
    }
    drop(service);
    popup::refresh();
}

/// Asks what to clear. `Some(true)`: pins too.
pub fn ask_clear(owner: HWND, lang: Lang) -> Option<bool> {
    let text = super::sys::wide(lang.pick(
        "Xoá lịch sử bộ nhớ tạm?\n\nCó: giữ lại các mục ghim.\nKhông: xoá tất cả, kể cả mục ghim.\nHuỷ: không xoá gì.",
        "Clear the clipboard history?\n\nYes: keep the pins.\nNo: remove everything, pins too.\nCancel: remove nothing.",
    ));
    let title = super::sys::wide("WinApril");
    match unsafe { MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_YESNOCANCEL | MB_ICONQUESTION | MB_DEFBUTTON3 | MB_TOPMOST) } {
        IDYES => Some(false),
        IDNO => Some(true),
        _ => None,
    }
}

/// WinApril's own download queue. It runs in this process and is only reached from the row menu.
struct Downloads(Lang);

impl Downloader for Downloads {
    fn add(&self, url: &str) -> Result<(), String> {
        winapril::downloads::enqueue(url).map_err(|()| self.0.pick("Không thêm được liên kết này vào danh sách tải.", "This link could not be added to the downloads.").into())
    }
}

/// Where a link can be handed over.
fn downloader(lang: Lang) -> Option<Box<dyn Downloader>> {
    Some(Box::new(Downloads(lang)))
}

/// Asks before a copied link is downloaded. Only the host name is shown: the rest may hold tokens.
pub(super) fn confirm_download(owner: HWND, lang: Lang, url: &str) -> bool {
    let site = winapril::clipboard::handoff::host(url);
    let text = super::sys::wide(&format!("{} {site}?", lang.pick("Tải tệp từ", "Download the file from")));
    let title = super::sys::wide("WinApril");
    unsafe { MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST) == IDYES }
}

/// The newest copied texts for the Canvas widget: number and first part. `None` while the history is
/// off. Anything that looks like a password or a key is left out.
pub fn recent(most: usize) -> Option<Vec<(u64, String)>> {
    let service = service();
    service.listener.as_ref()?;
    let store = service.store.as_ref()?;
    let texts = store.entries().iter().filter(|m| m.kind == Kind::Text && !rules::likely_secret(&m.preview));
    Some(texts.take(most).map(|m| (m.id, m.preview.clone())).collect())
}

/// Puts entry `id` on the clipboard again.
pub fn copy_entry(owner: HWND, id: u64, lang: Lang) {
    // gone in between: nothing to do
    let _ = paste::copy(owner, id, paste::Use::Copy, None, lang);
}

/// Puts a text of WinApril's own on the clipboard. It is not kept in the history.
pub fn put_text(owner: HWND, text: &str) {
    system::write(owner, &system::Raw::Text(text.into()));
}

/// True when there is history to show.
pub fn available() -> bool {
    service().store.is_some()
}

pub fn shutdown() {
    popup::close();
    CURRENT.fetch_add(1, Ordering::SeqCst);
    let listener = service().listener.take();
    drop(listener);
}
