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
use winapril::downloads::{self, Action, BrowserView, bridge, seen};
use windows_sys::Win32::System::{DataExchange::*, Memory::*, Registry::*};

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
pub fn apply(a: Action) {
    let app = app_dir();
    let old = || downloads::root().ok().map(|root| root.join("files"));
    let made = |dir: Option<PathBuf>| dir.filter(|d| std::fs::create_dir_all(d).is_ok()).is_some_and(|d| explore(&d));
    let show = |check, copied| downloads::set_browser(app.as_deref().map(|app| tab(app, check, copied)));
    let done = match a {
        Action::Folder => made(downloads::default_destination().or_else(old)),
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
