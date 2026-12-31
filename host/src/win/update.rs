//! The running half of updates: background jobs, the stored sign-in, and starting the checked installer.
//! What GitHub says is handled by `winapril::update`.

use super::{http::WinHttp, sys};
use winapril::{
    text::Lang,
    ui::{Offer, UpdateStatus, UpdateView},
    update::{self, DeviceCode, Error, Poll, Release, Token},
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RETRY: Duration = Duration::from_secs(15 * 60);

enum Done {
    Checked(Result<Option<Release>, Error>),
    Code(DeviceCode),
    SignedIn(Result<(), Error>),
    Downloaded(Result<(PathBuf, String), Error>),
}

struct Job {
    cancel: Arc<AtomicBool>,
    results: mpsc::Receiver<Done>,
}

#[derive(Default)]
struct Updater {
    data: PathBuf,
    host: isize,
    message: u32,
    status: UpdateStatus,
    release: Option<Release>,
    postponed: bool,
    code: Option<DeviceCode>,
    /// When the next daily check counts from.
    last: Option<SystemTime>,
    job: Option<Job>,
}

thread_local! {
    static UPDATER: RefCell<Updater> = RefCell::new(Updater::default());
}

/// What the host has to do after news from a job.
pub enum News {
    Nothing,
    /// Tell the user a version is there.
    Found(String),
    /// The sign-in code is ready: copy it and open the page.
    ShowCode(String, String),
    /// Signed in: look for updates now.
    CheckNow,
    /// The installer at this path matched its checksum (kept open so it cannot change).
    Install(PathBuf, String),
}

pub fn start(data: &Path, host: HWND, message: u32) {
    UPDATER.with_borrow_mut(|u| {
        u.data = data.to_path_buf();
        u.host = host as isize;
        u.message = message;
    });
}

pub fn client_id(setting: &str) -> Option<String> {
    let id = if setting.is_empty() { option_env!("WINAPRIL_GITHUB_CLIENT_ID").unwrap_or_default() } else { setting };
    update::client_id_ok(id).then(|| id.to_string())
}

fn token_file(data: &Path) -> PathBuf {
    data.join("github.dat")
}

fn load(data: &Path) -> Option<Token> {
    let clear = sys::unprotect(&std::fs::read(token_file(data)).ok()?)?;
    Token::parse(std::str::from_utf8(&clear).ok()?)
}

fn save(data: &Path, token: &Token) -> Result<(), Error> {
    let sealed = sys::protect(token.text().as_bytes()).ok_or_else(|| Error::Answer("Windows DPAPI".into()))?;
    std::fs::write(token_file(data), sealed).map_err(|e| Error::Answer(e.to_string()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Runs `call` with a token that works, renewing it once if needed.
fn with_token<T>(data: &Path, client_id: Option<&str>, cancel: &AtomicBool, call: impl Fn(&str) -> Result<T, Error>) -> Result<T, Error> {
    let mut token = load(data).ok_or(Error::SignIn)?;
    let renew = |old: &Token| -> Result<Token, Error> {
        let new = update::refresh(&WinHttp, client_id.ok_or(Error::SignIn)?, old, now())?;
        // signed out meanwhile: nothing is written back
        if !cancel.load(Ordering::SeqCst) {
            save(data, &new)?;
        }
        Ok(new)
    };
    let mut renewed = false;
    if token.expired(now()) {
        token = renew(&token)?;
        renewed = true;
    }
    match call(&token.access) {
        Err(Error::SignIn) if !renewed => call(&renew(&token)?.access),
        other => other,
    }
}

impl Updater {
    /// Starts `work` unless a job already runs.
    fn run(&mut self, work: impl FnOnce(&AtomicBool, &dyn Fn(Done)) + Send + 'static) -> bool {
        if self.job.is_some() {
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, results) = mpsc::channel();
        self.job = Some(Job { cancel: cancel.clone(), results });
        let (host, message) = (self.host, self.message);
        std::thread::spawn(move || {
            let send = |done| {
                if sender.send(done).is_ok() {
                    unsafe { PostMessageW(host as HWND, message, 0, 0) };
                }
            };
            work(&cancel, &send);
        });
        true
    }

    fn stop(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.code = None;
        self.status = UpdateStatus::Idle;
    }
}

pub fn view(lang: Lang, client: &str) -> UpdateView {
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
        signed_in: token_file(&u.data).exists(),
        has_client_id: client_id(client).is_some(),
        code: u.code.as_ref().map(|c| c.user_code.clone()).unwrap_or_default(),
    })
}

/// Looks for a newer release, when signed in.
pub fn check(client: &str, skipped: &str) {
    let client = client_id(client);
    let skipped = skipped.to_string();
    UPDATER.with_borrow_mut(|u| {
        let data = u.data.clone();
        if !token_file(&data).exists() {
            u.last = Some(SystemTime::now());
            return;
        }
        let started = u.run(move |cancel, send| {
            let found = with_token(&data, client.as_deref(), cancel, |token| update::check(&WinHttp, token, VERSION, &skipped));
            send(Done::Checked(found));
        });
        if started {
            u.status = UpdateStatus::Checking;
            u.last = Some(SystemTime::now());
        }
    });
}

/// True when the daily check is owed.
pub fn owed() -> bool {
    UPDATER.with_borrow(|u| u.job.is_none() && update::due(u.last, SystemTime::now()))
}

pub fn sign_in(client: &str) {
    let Some(client) = client_id(client) else { return };
    UPDATER.with_borrow_mut(|u| {
        let data = u.data.clone();
        let started = u.run(move |cancel, send| {
            let result = (|| {
                let code = update::device_start(&WinHttp, &client)?;
                send(Done::Code(code.clone()));
                let mut wait = code.interval;
                let until = now() + code.expires_in;
                while now() < until {
                    for _ in 0..wait * 5 {
                        if cancel.load(Ordering::SeqCst) {
                            return Err(Error::SignIn);
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    match update::device_poll(&WinHttp, &client, &code, now()) {
                        Ok(Poll::Done(_)) if cancel.load(Ordering::SeqCst) => return Err(Error::SignIn),
                        Ok(Poll::Done(token)) => return save(&data, &token),
                        Ok(Poll::SlowDown) => wait += 5,
                        Ok(Poll::Pending) | Err(Error::Network(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                Err(Error::Answer("expired_token".into()))
            })();
            send(Done::SignedIn(result));
        });
        if started {
            u.status = UpdateStatus::SigningIn;
        }
    });
}

pub fn cancel() {
    UPDATER.with_borrow_mut(Updater::stop);
}

pub fn sign_out() {
    UPDATER.with_borrow_mut(|u| {
        u.stop();
        u.release = None;
        let _ = std::fs::remove_file(token_file(&u.data));
    });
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

pub fn offered_version() -> Option<String> {
    UPDATER.with_borrow(|u| u.release.as_ref().map(|r| r.version.to_string()))
}

pub fn release_page() -> Option<String> {
    UPDATER.with_borrow(|u| u.release.as_ref().map(|r| r.page.clone()).filter(|p| !p.is_empty()))
}

pub fn verify_page() -> Option<String> {
    UPDATER.with_borrow(|u| u.code.as_ref().map(|c| c.url.clone()))
}

/// The user said yes: download, check, then `News::Install`.
pub fn download(client: &str) {
    let client = client_id(client);
    UPDATER.with_borrow_mut(|u| {
        let data = u.data.clone();
        let Some(release) = u.release.clone() else { return };
        // a check in progress gives way
        u.stop();
        u.run(move |cancel, send| {
            let folder = data.join("update");
            let target = folder.join(update::INSTALLER);
            let result = std::fs::create_dir_all(&folder).map_err(|e| Error::Network(e.to_string())).and_then(|()| {
                with_token(&data, client.as_deref(), cancel, |token| update::download(&WinHttp, token, &release, &target))
            });
            send(Done::Downloaded(result.map(|hash| (target, hash))));
        });
        u.status = UpdateStatus::Downloading;
    });
}

fn explain(error: &Error, lang: Lang) -> String {
    match error {
        Error::SignIn => lang.pick("Phiên đăng nhập GitHub đã hết. Hãy đăng nhập lại.", "The GitHub sign-in has ended. Sign in again.").into(),
        Error::NoAccess => lang.pick("Không đọc được kho: kiểm tra quyền và việc cài GitHub App.", "Cannot read the repository: check your access and the GitHub App install.").into(),
        Error::Network(e) => format!("{}: {e}", lang.pick("Lỗi mạng", "Network error")),
        Error::Answer(e) => format!("{}: {e}", lang.pick("GitHub từ chối hoặc trả lời lạ", "GitHub refused or answered oddly")),
        Error::Checksum => lang.pick("SHA-256 không khớp: đã bỏ tệp tải về, không cài gì.", "SHA-256 does not match: the download was removed, nothing was installed.").into(),
    }
}

/// Takes what the job sent.
pub fn receive(lang: Lang) -> Vec<News> {
    UPDATER.with_borrow_mut(|u| {
        let mut news = Vec::new();
        while let Some(done) = u.job.as_ref().and_then(|j| j.results.try_recv().ok()) {
            // only a code leaves the job running
            if !matches!(done, Done::Code(_)) {
                u.job = None;
                u.code = None;
            }
            match done {
                Done::Code(code) => {
                    news.push(News::ShowCode(code.user_code.clone(), code.url.clone()));
                    u.code = Some(code);
                }
                Done::Checked(Ok(release)) => {
                    u.postponed = false;
                    u.status = if release.is_some() { UpdateStatus::Idle } else { UpdateStatus::UpToDate };
                    news.push(release.as_ref().map_or(News::Nothing, |r| News::Found(r.version.to_string())));
                    u.release = release;
                }
                Done::Checked(Err(error)) => {
                    // offline at start: try again soon, not tomorrow
                    if matches!(error, Error::Network(_)) {
                        u.last = SystemTime::now().checked_sub(update::INTERVAL - RETRY);
                    }
                    forget_if_refused(&u.data, &error);
                    u.status = UpdateStatus::Failed(explain(&error, lang));
                }
                Done::SignedIn(Ok(())) => {
                    u.status = UpdateStatus::Idle;
                    news.push(News::CheckNow);
                }
                Done::Downloaded(Ok((path, hash))) => {
                    u.status = UpdateStatus::Idle;
                    news.push(News::Install(path, hash));
                }
                Done::SignedIn(Err(error)) | Done::Downloaded(Err(error)) => {
                    forget_if_refused(&u.data, &error);
                    u.status = UpdateStatus::Failed(explain(&error, lang));
                }
            }
        }
        news
    })
}

fn forget_if_refused(data: &Path, error: &Error) {
    if *error == Error::SignIn {
        let _ = std::fs::remove_file(token_file(data));
    }
}

/// Checks the file once more and starts it while nothing can write to it.
pub fn install(path: &Path, hash: &str, lang: Lang) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    let started = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|_| Error::Checksum)
        .and_then(|mut file| {
            update::verify(&mut file, hash)?;
            std::process::Command::new(path).spawn().map(drop).map_err(|e| Error::Answer(e.to_string()))
        });
    if let Err(error) = &started {
        UPDATER.with_borrow_mut(|u| u.status = UpdateStatus::Failed(explain(error, lang)));
    }
    started.is_ok()
}
