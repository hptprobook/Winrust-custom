//! Using an entry: put it on the clipboard and, when it is safe, type Ctrl+V into the window the
//! popup was opened from.

use super::{
    describe, now, service,
    system::{self, Raw},
};
use std::{cell::Cell, cell::RefCell, time::Instant};
use winapril::{clipboard::{Clip, codec}, text::Lang};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{DataExchange::GetClipboardSequenceNumber, Threading::GetCurrentProcessId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Use {
    Paste,
    /// Files go as their paths; text is always kept without formatting.
    Plain,
    Copy,
}

#[derive(Clone, Copy)]
struct Pending {
    target: isize,
    sequence: u32,
    started: Instant,
    front_since: Option<Instant>,
}

thread_local! {
    static PENDING: Cell<Option<Pending>> = const { Cell::new(None) };
    static TIMER: Cell<usize> = const { Cell::new(0) };
    static SAY: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The window in front, when pasting into it later makes sense.
pub fn target() -> Option<isize> {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() || super::super::sys::window_pid(front) == GetCurrentProcessId() {
            return None;
        }
        let mut name = [0u16; 64];
        let len = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..len]);
        // the taskbar and the desktop take no paste
        (!matches!(class.as_str(), "Shell_TrayWnd" | "Progman" | "WorkerW" | "topbar")).then_some(front as isize)
    }
}

/// A window of an elevated program does not take our keys: Windows drops them silently.
fn reachable(window: HWND) -> bool {
    let own = system::integrity(unsafe { GetCurrentProcessId() });
    let theirs = system::integrity(super::super::sys::window_pid(window));
    unsafe { IsWindow(window) != 0 && matches!((own, theirs), (Some(a), Some(b)) if b <= a) }
}

fn content(id: u64, plain: bool, lang: Lang) -> Result<Raw, String> {
    let mut service = service();
    let store = service.store.as_mut().ok_or_else(String::new)?;
    let clip = store.load(id).map_err(|e| describe(e, lang).to_string())?;
    Ok(match clip {
        Clip::Text(text) => Raw::Text(text),
        Clip::Image { data, raw_len, .. } => Raw::Dib(codec::decompress(&data, raw_len).ok_or_else(|| lang.pick("Không mở được ảnh này.", "This picture cannot be opened.").to_string())?),
        Clip::Files(files) if plain => Raw::Text(files.join("\r\n")),
        Clip::Files(files) => {
            let there: Vec<String> = files.into_iter().filter(|f| std::path::Path::new(f).exists()).collect();
            if there.is_empty() {
                return Err(lang.pick("Các tệp này không còn.", "These files are gone.").into());
            }
            Raw::Files(there)
        }
    })
}

/// Puts entry `id` on the clipboard. `Ok(Some(why))`: copied, but not to be pasted.
pub fn copy(owner: HWND, id: u64, how: Use, target: Option<isize>, lang: Lang) -> Result<Option<String>, String> {
    let content = content(id, how == Use::Plain, lang)?;
    if !system::write(owner, &content) {
        return Err(lang.pick("Không ghi được bộ nhớ tạm, thử lại.", "The clipboard could not be written, try again.").into());
    }
    if let Some(store) = service().store.as_mut() {
        let _ = store.touch(id, now());
    }
    if how == Use::Copy {
        return Ok(None);
    }
    Ok(match target {
        None => Some(lang.pick("Đã sao chép — nhấn Ctrl+V để dán.", "Copied — press Ctrl+V to paste.").into()),
        Some(window) if !reachable(window as HWND) => Some(lang.pick("Đã sao chép. Cửa sổ kia đã đóng hoặc chạy quyền cao hơn: tự nhấn Ctrl+V.", "Copied. That window is gone or elevated: press Ctrl+V yourself.").into()),
        Some(_) => None,
    })
}

/// Brings `target` forward and pastes once no key of ours is still held.
pub fn paste_into(target: isize, lang: Lang) {
    unsafe {
        PENDING.set(Some(Pending { target, sequence: GetClipboardSequenceNumber(), started: Instant::now(), front_since: None }));
        SAY.set(lang.pick("Đã sao chép — nhấn Ctrl+V để dán.", "Copied — press Ctrl+V to paste.").into());
        SetForegroundWindow(target as HWND);
        TIMER.set(SetTimer(std::ptr::null_mut(), TIMER.get(), 20, Some(step)));
    }
}

fn held() -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN].into_iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k)) } < 0)
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } }
}

unsafe extern "system" fn step(_: HWND, _: u32, timer: usize, _: u32) {
    let done = || unsafe {
        KillTimer(std::ptr::null_mut(), timer);
        TIMER.set(0);
        PENDING.set(None);
    };
    let Some(mut pending) = PENDING.get() else { return done() };
    // someone copied something else meanwhile: that must not be pasted
    if unsafe { GetClipboardSequenceNumber() } != pending.sequence {
        return done();
    }
    let front = unsafe { GetForegroundWindow() } as isize == pending.target;
    pending.front_since = front.then(|| pending.front_since.unwrap_or_else(Instant::now));
    PENDING.set(Some(pending));
    if !held() && pending.front_since.is_some_and(|t| t.elapsed().as_millis() >= 30) {
        done();
        let keys = [key(VK_CONTROL, false), key(u16::from(b'V'), false), key(u16::from(b'V'), true), key(VK_CONTROL, true)];
        unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) };
    } else if pending.started.elapsed().as_millis() > 1500 {
        done();
        super::super::report(super::super::host(), &[SAY.with_borrow(Clone::clone)]);
    }
}
