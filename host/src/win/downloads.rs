use super::sys::wide;
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::null_mut,
    sync::mpsc,
    time::Duration,
};
use winapril::downloads::{self, Action, BrowserView, Job, bridge, seen};
use winapril::text::Lang;
use windows_sys::Win32::System::{DataExchange::*, Memory::*, Registry::*};
use windows_sys::Win32::UI::{
    Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW},
    WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MessageBoxW, SW_SHOWNORMAL},
};

const NO_WINDOW: u32 = 0x0800_0000;
/// Room for a hundred long links.
const CLIPBOARD_UNITS: usize = 256 * 1024;

/// `HKEY_CURRENT_USER` only.
struct User;
impl bridge::Registry for User {
    fn get(&self, key: &str) -> Option<String> {
        let (key, mut data) = (wide(key), [0u16; 1024]);
        let mut size = size_of_val(&data) as u32;
        // the default value of the key
        let found = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, null_mut(), data.as_mut_ptr().cast(), &mut size) };
        (found == 0).then(|| String::from_utf16_lossy(&data[..data.iter().position(|&c| c == 0).unwrap_or(data.len())]))
    }
    fn set(&self, key: &str, value: &str) -> bool {
        let (key, value) = (wide(key), wide(value));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) == 0 }
    }
    fn delete(&self, key: &str) -> bool {
        let key = wide(key);
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr()) == 0 }
    }
}

fn app_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn tab(app: &Path, check: Option<bool>, copied: bool) -> BrowserView {
    let seen = downloads::root().map(|dir| seen::read(&dir)).unwrap_or_default();
    BrowserView {
        states: bridge::BROWSERS.map(|b| bridge::state(&User, b, app)),
        seen: bridge::BROWSERS.map(|b| seen.get(b.code()).cloned()),
        check,
        folder: app.join("extension").display().to_string(),
        copied,
    }
}

/// Starts the host program as a browser would and asks it to answer.
fn ping(app: &Path) -> bool {
    let shipped: serde_json::Value = serde_json::from_str(include_str!("../../../browser/native.json")).unwrap_or_default();
    let Some(origin) = shipped["allowed_origins"][0].as_str() else { return false };
    let Ok(mut child) = Command::new(app.join("WinAprilNative.exe"))
        .arg(origin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
    else {
        return false;
    };
    let message = br#"{"v":2,"op":"ping"}"#;
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(&(message.len() as u32).to_le_bytes()).and_then(|()| input.write_all(message)).is_ok());
    let output = child.stdout.take();
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reply = Vec::new();
        let _ = output.map(|o| o.take(64 * 1024).read_to_end(&mut reply));
        let _ = done.send(reply);
    });
    let reply = answer.recv_timeout(Duration::from_secs(5)).ok();
    let _ = child.kill();
    let _ = child.wait();
    sent && reply
        .and_then(|r| serde_json::from_slice::<serde_json::Value>(r.get(4..)?).ok())
        .is_some_and(|v| v["ok"] == true)
}

fn copy(text: &str) -> bool {
    let units = wide(text);
    unsafe {
        if OpenClipboard(super::sys::find_window(super::CLASS, None)) == 0 {
            return false;
        }
        let mut done = false;
        let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if !memory.is_null() && EmptyClipboard() != 0 {
            let at = GlobalLock(memory);
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(units.as_ptr(), at.cast::<u16>(), units.len());
                GlobalUnlock(memory);
                done = !SetClipboardData(13, memory).is_null();
            }
        }
        CloseClipboard();
        done
    }
}

fn explore(dir: &Path) -> bool {
    Command::new("explorer.exe").arg(dir).spawn().is_ok()
}

fn job(id: u64) -> Option<Job> {
    downloads::view().queue.jobs.into_iter().find(|j| j.id == id)
}

/// Opens a finished file with the program Windows has for it. A downloaded file keeps its mark, so
/// Windows still asks before running a program.
fn open_file(file: &Path) -> bool {
    let (verb, name) = (wide("open"), wide(&file.display().to_string()));
    let dir = wide(&file.parent().map(|d| d.display().to_string()).unwrap_or_default());
    // SAFETY: the strings are NUL terminated and outlive the call
    let result = unsafe { ShellExecuteW(super::panel::owner(), verb.as_ptr(), name.as_ptr(), std::ptr::null(), dir.as_ptr(), SW_SHOWNORMAL) };
    result as isize > 32
}

/// The caller has checked that this is a web address.
fn open_link(link: &str) -> bool {
    let (verb, name) = (wide("open"), wide(link));
    // SAFETY: the strings are NUL terminated and outlive the call
    let result = unsafe { ShellExecuteW(super::panel::owner(), verb.as_ptr(), name.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    result as isize > 32
}

/// The folder with the file marked; only the folder when the file has been moved away.
fn show_file(j: &Job) -> bool {
    match downloads::file_of(j) {
        Some(file) if file.is_file() => Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", file.display()))
            .spawn()
            .is_ok(),
        file => file
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| Some(PathBuf::from(&j.dir)))
            .is_some_and(|d| d.is_dir() && explore(&d)),
    }
}

/// Cancelling deletes what has arrived; pausing does not.
fn confirm_cancel(name: &str, lang: Lang) -> bool {
    let question = wide(&match lang {
        Lang::Vi => format!("Huỷ tải \"{name}\"?\n\nPhần đã tải sẽ bị xoá, lần sau phải tải lại từ đầu. Muốn giữ lại, chọn Không rồi bấm Tạm dừng."),
        Lang::En => format!("Cancel \"{name}\"?\n\nWhat has been downloaded is deleted and must be downloaded again. To keep it, choose No and press Pause."),
    });
    // SAFETY: the strings are NUL terminated and outlive the call
    unsafe { MessageBoxW(super::panel::owner(), question.as_ptr(), wide("WinApril").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

/// Asks, then moves the file to the Recycle Bin. `None` when the user says no.
fn recycle(file: &Path, lang: Lang) -> Option<bool> {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let question = wide(&match lang {
        Lang::Vi => format!("Chuyển \"{name}\" vào Thùng rác và xóa khỏi danh sách?"),
        Lang::En => format!("Move \"{name}\" to the Recycle Bin and remove it from the list?"),
    });
    let title = wide("WinApril");
    // the list of files ends with two NULs
    let mut from = wide(&file.display().to_string());
    from.push(0);
    // SAFETY: the strings are NUL terminated and outlive both calls
    unsafe {
        if MessageBoxW(super::panel::owner(), question.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
            return None;
        }
        let mut operation: SHFILEOPSTRUCTW = std::mem::zeroed();
        operation.hwnd = super::panel::owner();
        operation.wFunc = FO_DELETE;
        operation.pFrom = from.as_ptr();
        // Windows still warns when the drive has no Recycle Bin
        operation.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING) as u16;
        let done = SHFileOperationW(&mut operation) == 0;
        Some(done && operation.fAnyOperationsAborted == 0)
    }
}

pub(super) fn clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(13);
        let mut s = None;
        if !h.is_null() {
            let size = GlobalSize(h) / 2;
            let ptr = GlobalLock(h).cast::<u16>();
            if !ptr.is_null() {
                let data = std::slice::from_raw_parts(ptr, size.min(CLIPBOARD_UNITS));
                s = data
                    .iter()
                    .position(|&c| c == 0)
                    .and_then(|n| String::from_utf16(&data[..n]).ok());
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        s
    }
}
pub fn apply(a: Action, lang: Lang) {
    let app = app_dir();
    let old = || downloads::root().ok().map(|root| root.join("files"));
    let made = |dir: Option<PathBuf>| dir.filter(|d| std::fs::create_dir_all(d).is_ok()).is_some_and(|d| explore(&d));
    let show = |check, copied| downloads::set_browser(app.as_deref().map(|app| tab(app, check, copied)));
    let done = match a {
        Action::Folder => {
            let chosen = downloads::view().queue.folder;
            let chosen = (!chosen.is_empty()).then(|| PathBuf::from(chosen));
            made(chosen.or_else(downloads::default_destination).or_else(old))
        }
        Action::ChooseFolder => {
            let title = lang.pick("Chọn thư mục lưu tệp tải xuống", "Choose where downloads are saved");
            super::sys::pick_folder(super::panel::owner(), title)
                .is_none_or(|folder| downloads::set_folder(Some(Path::new(&folder))).is_ok())
        }
        Action::DefaultFolder => downloads::set_folder(None).is_ok(),
        Action::OpenFile(id) => job(id)
            .and_then(|j| downloads::file_of(&j))
            .is_some_and(|f| f.is_file() && open_file(&f)),
        Action::ShowFile(id) => job(id).is_some_and(|j| show_file(&j)),
        // only web addresses: the shell would run anything else
        Action::OpenLink(id) => job(id)
            .filter(|j| j.link.starts_with("https://") || j.link.starts_with("http://"))
            .is_some_and(|j| open_link(&j.link)),
        Action::CopyLink(id) => {
            let done = job(id).is_some_and(|j| !j.link.is_empty() && copy(&j.link));
            downloads::set_copied(done);
            done
        }
        Action::DeleteFile(id) => {
            let Some(file) = job(id).and_then(|j| downloads::file_of(&j)) else {
                return downloads::set_error(true);
            };
            // a file that is already gone only leaves the list
            let done = if file.is_file() {
                match recycle(&file, lang) {
                    Some(done) => done,
                    None => return,
                }
            } else {
                true
            };
            if done {
                return downloads::action(Action::Remove(id), None);
            }
            false
        }
        Action::Cancel(id) => {
            use downloads::Status::{Cancelled, Choose, Done, Held};
            let partial = job(id).filter(|j| !matches!(j.status, Done | Cancelled | Choose | Held));
            if partial.is_some_and(|j| !confirm_cancel(&j.name, lang)) {
                return;
            }
            return downloads::action(a, None);
        }
        Action::OldFolder => made(old()),
        Action::Browser(true) => {
            show(None, false);
            true
        }
        Action::Browser(false) => {
            downloads::set_browser(None);
            true
        }
        Action::Connect(browser) | Action::Disconnect(browser) => {
            let done = app.as_deref().is_some_and(|app| {
                if matches!(a, Action::Connect(_)) {
                    bridge::connect(&User, browser, app)
                } else {
                    bridge::disconnect(&User, browser, app)
                }
            });
            show(None, false);
            done
        }
        Action::Check => {
            let answered = app.as_deref().is_some_and(ping);
            show(Some(answered), false);
            true
        }
        Action::ExtensionFolder => app.as_deref().map(|app| app.join("extension")).filter(|d| d.is_dir()).is_some_and(|d| explore(&d)),
        Action::CopyPath => {
            let done = app.as_deref().is_some_and(|app| copy(&app.join("extension").display().to_string()));
            show(None, done);
            done
        }
        _ => return downloads::action(a, if a == Action::Paste { clipboard() } else { None }),
    };
    downloads::set_error(!done);
}
