//! The running half of updates: background jobs and starting the checked installer.
//! What GitHub says is handled by `winapril::update`.

use super::http::WinHttp;
use winapril::{
    text::Lang,
    ui::{Offer, UpdateStatus, UpdateView},
    update::{self, Error, Release},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Child,
    sync::mpsc,
    time::{Duration, SystemTime},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RETRY: Duration = Duration::from_secs(15 * 60);
/// GitHub counts anonymous questions by the hour.
const BUSY_RETRY: Duration = Duration::from_secs(60 * 60);
/// What the installer is started with: no questions, its progress and errors in view, and WinApril opened again.
const INSTALL: [&str; 4] = ["/SILENT", "/SP-", "/NORESTART", "/WINAPRILUPDATE"];

enum Done {
    Checked(Result<Option<Release>, Error>),
    Progress(u8),
    Downloaded(Result<(PathBuf, String), Error>),
}

#[derive(Default)]
struct Updater {
    data: PathBuf,
    host: isize,
    message: u32,
    status: UpdateStatus,
    release: Option<Release>,
    postponed: bool,
    /// When the next daily check counts from.
    last: Option<SystemTime>,
    job: Option<mpsc::Receiver<Done>>,
    installer: Option<Child>,
}

thread_local! {
    static UPDATER: RefCell<Updater> = RefCell::new(Updater::default());
}

/// What the host has to do after news from a job.
pub enum News {
    Nothing,
    /// Tell the user a version is there.
    Found(String),
    /// The installer at this path matched its checksum (kept open so it cannot change).
    Install(PathBuf, String),
}

pub fn start(data: &Path, host: HWND, message: u32) {
    // the sign-in of 0.2.0: no longer used, removed without being read
    let _ = std::fs::remove_file(data.join("github.dat"));
    UPDATER.with_borrow_mut(|u| {
        u.data = data.to_path_buf();
        u.host = host as isize;
        u.message = message;
    });
}

impl Updater {
    /// Starts `work` unless a job already runs.
    fn run(&mut self, work: impl FnOnce(&dyn Fn(Done)) + Send + 'static) -> bool {
        if self.job.is_some() {
            return false;
        }
        let (sender, results) = mpsc::channel();
        self.job = Some(results);
        let (host, message) = (self.host, self.message);
        std::thread::spawn(move || {
            work(&|done| {
                if sender.send(done).is_ok() {
                    unsafe { PostMessageW(host as HWND, message, 0, 0) };
                }
            });
        });
        true
    }
}

pub fn view(lang: Lang) -> UpdateView {
    UPDATER.with_borrow(|u| UpdateView {
        current: VERSION.into(),
        status: u.status.clone(),
        offer: u.release.as_ref().map(|r| Offer {
            version: r.version.to_string(),
            prerelease: r.prerelease,
            notes: if r.notes.trim().is_empty() {
                vec![lang.pick("Không có ghi chú phát hành.", "No release notes.").into()]
            } else {
                update::lines(&r.notes, 96, 9)
            },
        }),
        postponed: u.postponed,
    })
}

/// Looks for a newer release.
pub fn check(skipped: &str) {
    let skipped = skipped.to_string();
    UPDATER.with_borrow_mut(|u| {
        if u.installer.is_some() {
            return;
        }
        let started = u.run(move |send| send(Done::Checked(update::check(&WinHttp, VERSION, &skipped))));
        if started {
            u.status = UpdateStatus::Checking;
            u.last = Some(SystemTime::now());
        }
    });
}

/// True when the daily check is owed.
pub fn owed() -> bool {
    UPDATER.with_borrow(|u| u.job.is_none() && u.installer.is_none() && update::due(u.last, SystemTime::now()))
}

pub fn later() {
    UPDATER.with_borrow_mut(|u| u.postponed = true);
}

/// Forgets the offered version and returns it, to be remembered in the settings.
pub fn skip() -> Option<String> {
    UPDATER.with_borrow_mut(|u| {
        if u.job.is_some() {
            return None;
        }
        u.release.take().map(|r| r.version.to_string())
    })
}

pub fn release_page() -> Option<String> {
    UPDATER.with_borrow(|u| u.release.as_ref().map(|r| r.page.clone()).filter(|p| !p.is_empty()))
}

/// The user asked for it: download, check, then `News::Install`.
pub fn download() {
    UPDATER.with_borrow_mut(|u| {
        let data = u.data.clone();
        let Some(release) = u.release.clone() else { return };
        if u.installer.is_some() || matches!(u.status, UpdateStatus::Downloading(_)) {
            return;
        }
        // a check in progress gives way
        u.job = None;
        u.status = UpdateStatus::Downloading(0);
        u.run(move |send| {
            let folder = data.join("update");
            let target = folder.join(update::INSTALLER);
            let result = std::fs::create_dir_all(&folder)
                .map_err(|e| Error::Network(e.to_string()))
                .and_then(|()| update::download(&WinHttp, &release, &target, &|p| send(Done::Progress(p))));
            send(Done::Downloaded(result.map(|hash| (target, hash))));
        });
    });
}

fn explain(error: &Error, lang: Lang) -> String {
    match error {
        Error::Busy => lang.pick("GitHub đang giới hạn số lần hỏi. Hãy thử lại sau.", "GitHub is limiting requests. Try again later.").into(),
        Error::Network(e) => format!("{}: {e}", lang.pick("Lỗi mạng", "Network error")),
        Error::Answer(e) => format!("{}: {e}", lang.pick("GitHub từ chối hoặc trả lời lạ", "GitHub refused or answered oddly")),
        Error::Checksum => lang.pick("SHA-256 không khớp: đã bỏ tệp tải về, không cài gì.", "SHA-256 does not match: the download was removed, nothing was installed.").into(),
    }
}

/// Takes what the job sent.
pub fn receive(lang: Lang) -> Vec<News> {
    UPDATER.with_borrow_mut(|u| {
        let mut news = Vec::new();
        while let Some(done) = u.job.as_ref().and_then(|j| j.try_recv().ok()) {
            // only progress leaves the job running
            if !matches!(done, Done::Progress(_)) {
                u.job = None;
            }
            match done {
                Done::Progress(percent) => u.status = UpdateStatus::Downloading(percent),
                Done::Checked(Ok(release)) => {
                    u.postponed = false;
                    u.status = if release.is_some() { UpdateStatus::Idle } else { UpdateStatus::UpToDate };
                    news.push(release.as_ref().map_or(News::Nothing, |r| News::Found(r.version.to_string())));
                    u.release = release;
                }
                Done::Checked(Err(error)) => {
                    // offline at start, or asked too often: try again soon, not tomorrow
                    let wait = match error {
                        Error::Network(_) => Some(RETRY),
                        Error::Busy => Some(BUSY_RETRY),
                        _ => None,
                    };
                    if let Some(wait) = wait {
                        u.last = SystemTime::now().checked_sub(update::INTERVAL - wait);
                    }
                    u.status = UpdateStatus::Failed(explain(&error, lang));
                }
                Done::Downloaded(Ok((path, hash))) => {
                    u.status = UpdateStatus::Installing;
                    news.push(News::Install(path, hash));
                }
                Done::Downloaded(Err(error)) => u.status = UpdateStatus::Failed(explain(&error, lang)),
            }
        }
        news
    })
}

/// A finished update closes this host first: an installer that ended while it still runs installed nothing.
/// True when that has just been seen.
pub fn installer_gave_up(lang: Lang) -> bool {
    UPDATER.with_borrow_mut(|u| {
        if !u.installer.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            return false;
        }
        u.installer = None;
        u.status = UpdateStatus::Failed(lang.pick("Bộ cài đã dừng và chưa cài xong. Hãy thử lại.", "The installer stopped before it finished. Try again.").into());
        true
    })
}

/// Checks the file once more and starts it while nothing can write to it.
pub fn install(path: &Path, hash: &str, lang: Lang) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let started = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|_| Error::Checksum)
        .and_then(|mut file| {
            update::verify(&mut file, hash)?;
            std::process::Command::new(path).args(INSTALL).spawn().map_err(|e| Error::Answer(e.to_string()))
        });
    UPDATER.with_borrow_mut(|u| match started {
        Ok(child) => u.installer = Some(child),
        Err(error) => u.status = UpdateStatus::Failed(explain(&error, lang)),
    });
}
