//! Hears of each copy through `WM_CLIPBOARDUPDATE` on a thread of its own; there is no polling.
//! It exists only while history is on and not paused, and what was copied before is never read.

use super::{
    CHANGED, CURRENT, describe, now, service,
    system::{self, Raw},
};
use super::super::sys::wide;
use sha2::{Digest, Sha256};
use std::{cell::Cell, ptr::null_mut, sync::atomic::Ordering, sync::mpsc, thread::JoinHandle};
use winapril::clipboard::{Clip, Error, MAX_IMAGE_BYTES, codec, dib, rules};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{
        DataExchange::{AddClipboardFormatListener, GetClipboardOwner, GetClipboardSequenceNumber, RemoveClipboardFormatListener},
        LibraryLoader::GetModuleHandleW,
    },
    UI::WindowsAndMessaging::*,
};

const CLASS: &str = "WinAprilClipboardListener";

thread_local! {
    static GENERATION: Cell<u64> = const { Cell::new(0) };
    static HOST: Cell<isize> = const { Cell::new(0) };
    /// The clipboard change already seen.
    static SEEN: Cell<u32> = const { Cell::new(0) };
}

pub struct Listener {
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(generation: u64, host: isize) -> Option<Listener> {
        // taken before the thread runs: what is on the clipboard now stays unread
        let seen = unsafe { GetClipboardSequenceNumber() };
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || unsafe {
                GENERATION.set(generation);
                HOST.set(host);
                SEEN.set(seen);
                let class = wide(CLASS);
                let instance = GetModuleHandleW(std::ptr::null());
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
                let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), instance, std::ptr::null());
                if window.is_null() || AddClipboardFormatListener(window) == 0 {
                    if !window.is_null() {
                        DestroyWindow(window);
                    }
                    let _ = ready.send(0);
                    return;
                }
                let _ = ready.send(window as isize);
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            })
            .ok()?;
        let window = started.recv().ok().filter(|w| *w != 0)?;
        Some(Listener { window, thread: Some(thread) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn current() -> bool {
    CURRENT.load(Ordering::SeqCst) == GENERATION.get()
}

/// The copied text, under the same rules as the history: nothing its source marks as private,
/// nothing from an excluded program.
pub fn copied_text(window: HWND, excluded: &[String]) -> Option<String> {
    let programs: Vec<String> = [unsafe { GetClipboardOwner() }, unsafe { GetForegroundWindow() }].into_iter().filter(|w| !w.is_null()).filter_map(system::program_of).collect();
    if rules::excluded(excluded, programs.iter().map(String::as_str)) {
        return None;
    }
    match system::read(window)? {
        Raw::Text(text) => Some(text),
        _ => None,
    }
}

fn capture(window: HWND) {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if sequence == SEEN.replace(sequence) || !current() {
        return;
    }
    let config = service().config.clone();
    // the program that put it there and the one in front: either may be excluded
    let programs: Vec<String> = [unsafe { GetClipboardOwner() }, unsafe { GetForegroundWindow() }].into_iter().filter(|w| !w.is_null()).filter_map(system::program_of).collect();
    if rules::excluded(&config.excluded, programs.iter().map(String::as_str)) {
        return;
    }
    let Some(raw) = system::read(window) else { return };
    let clip = match raw {
        Raw::Text(text) => {
            if config.skip_secrets && rules::likely_secret(&text) {
                return;
            }
            Clip::Text(text)
        }
        Raw::Files(files) => Clip::Files(files),
        Raw::Dib(raw) => {
            let Some((width, height)) = dib::dimensions(&raw) else { return };
            let Some(data) = codec::compress(&raw).filter(|d| d.len() <= MAX_IMAGE_BYTES) else { return };
            Clip::Image { data, raw_len: raw.len() as u64, width, height, digest: Sha256::digest(&raw).into(), thumb: dib::thumbnail(&raw) }
        }
    };
    let mut service = service();
    // paused or switched off while this was read
    if !current() {
        return;
    }
    let Some(store) = service.store.as_mut() else { return };
    let problem = match store.add(&clip, now()) {
        // an item over its limit is simply not kept
        Ok(_) | Err(Error::Rejected) => None,
        Err(e) => Some(describe(e, config.lang).to_string()),
    };
    service.problem = problem;
    drop(service);
    unsafe { PostMessageW(HOST.get() as HWND, CHANGED, 0, 0) };
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_CLIPBOARDUPDATE => capture(window),
            WM_CLOSE => {
                RemoveClipboardFormatListener(window);
                DestroyWindow(window);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wp, lp),
        }
        0
    }
}
